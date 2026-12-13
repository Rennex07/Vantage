use std::{
    collections::BTreeMap,
    fs, io,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::fs::MetadataExt,
    },
    path::Path,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Identity {
    pub pid: i32,
    started_at: u64,
}

pub(super) struct Process {
    pub identity: Identity,
    pub name: String,
    pub resident: u64,
    pub cpu: Option<f64>,
    pub can_end: bool,
    ticks: u64,
}

#[derive(Clone, Copy)]
struct CpuTime {
    total: u64,
    idle: u64,
}

impl CpuTime {
    fn parse(text: &str) -> Option<Self> {
        let mut fields = text.lines().next()?.split_ascii_whitespace();
        if fields.next()? != "cpu" {
            return None;
        }
        // Guest time is already included in user and nice.
        let [user, nice, system, idle, wait, irq, softirq, steal] =
            std::array::from_fn(|_| fields.next().and_then(|field| field.parse::<u64>().ok()));
        let idle = idle? + wait?;
        Some(Self {
            total: user? + nice? + system? + idle + irq? + softirq? + steal?,
            idle,
        })
    }
}

pub(super) struct Memory {
    pub used: u64,
    pub total: u64,
}

impl Memory {
    fn parse(text: &str) -> Option<Self> {
        let bytes = |name: &str| {
            text.lines()
                .find_map(|line| line.strip_prefix(name))?
                .split_ascii_whitespace()
                .next()?
                .parse::<u64>()
                .ok()?
                .checked_mul(1024)
        };
        let available = bytes("MemAvailable:")?;
        let total = bytes("MemTotal:")?;
        (total > 0).then_some(Self {
            used: total.saturating_sub(available),
            total,
        })
    }
}

struct Stat<'a> {
    name: &'a str,
    state: &'a str,
    ticks: u64,
    started_at: u64,
    resident_pages: u64,
}

impl<'a> Stat<'a> {
    fn parse(text: &'a str) -> Option<Self> {
        let (_, rest) = text.split_once('(')?;
        // A process name may itself contain spaces and parentheses.
        let (name, tail) = rest.rsplit_once(')')?;
        let mut fields = tail.split_ascii_whitespace();
        let state = fields.next()?;
        let user: u64 = fields.nth(10)?.parse().ok()?; // Field 14: utime.
        let system: u64 = fields.next()?.parse().ok()?;
        let started_at = fields.nth(6)?.parse().ok()?; // Field 22: starttime.
        let resident: i64 = fields.nth(1)?.parse().ok()?; // Field 24: rss.
        Some(Self {
            name,
            state,
            ticks: user.saturating_add(system),
            started_at,
            resident_pages: resident.max(0) as u64,
        })
    }
}

fn can_end(pid: i32, state: &str, path: &Path) -> bool {
    pid > 1
        && pid as u32 != std::process::id()
        && !matches!(state, "Z" | "X")
        && fs::metadata(path).is_ok_and(|metadata| metadata.uid() == unsafe { libc::geteuid() })
}

fn fraction(value: u64, total: u64) -> Option<f64> {
    (total > 0).then(|| (value as f64 / total as f64).min(1.0))
}

pub(super) struct Snapshot {
    pub processes: BTreeMap<i32, Process>,
    pub cpu: Option<f64>,
    pub memory: Option<Memory>,
    time: Option<CpuTime>,
}

impl Snapshot {
    pub fn read(previous: Option<&Self>) -> io::Result<Self> {
        let time = fs::read_to_string("/proc/stat")
            .ok()
            .and_then(|text| CpuTime::parse(&text));
        let interval = time.zip(previous.and_then(|sample| sample.time));
        let elapsed = interval.and_then(|(now, last)| now.total.checked_sub(last.total));
        let cpu = interval.zip(elapsed).and_then(|((now, last), elapsed)| {
            fraction(
                elapsed.saturating_sub(now.idle.saturating_sub(last.idle)),
                elapsed,
            )
        });
        let memory = fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|text| Memory::parse(&text));
        let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(0) as u64;

        let processes = fs::read_dir("/proc")?
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let pid: i32 = entry.file_name().to_str()?.parse().ok()?;
                let path = entry.path();
                let bytes = fs::read(path.join("stat")).ok()?;
                let text = String::from_utf8_lossy(&bytes);
                let stat = Stat::parse(&text)?;
                let identity = Identity {
                    pid,
                    started_at: stat.started_at,
                };
                let cpu = previous
                    .and_then(|sample| sample.processes.get(&pid))
                    .filter(|process| process.identity == identity)
                    .and_then(|process| stat.ticks.checked_sub(process.ticks))
                    .zip(elapsed)
                    .and_then(|(ticks, elapsed)| fraction(ticks, elapsed));
                Some((
                    pid,
                    Process {
                        identity,
                        name: stat.name.replace(char::is_control, " "),
                        resident: stat.resident_pages.saturating_mul(page_size),
                        cpu,
                        can_end: can_end(pid, stat.state, &path),
                        ticks: stat.ticks,
                    },
                ))
            })
            .collect();
        Ok(Self {
            processes,
            cpu,
            memory,
            time,
        })
    }
}

pub(super) struct EndTask(OwnedFd);

impl EndTask {
    pub fn open(identity: Identity) -> io::Result<Self> {
        let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, identity.pid, 0_u32) };
        if fd == -1 {
            return Err(io::Error::last_os_error());
        }
        // Keep the same kernel process reference throughout the confirmation dialog.
        let fd = unsafe { OwnedFd::from_raw_fd(fd as i32) };
        let path = Path::new("/proc").join(identity.pid.to_string());
        let bytes = fs::read(path.join("stat"))?;
        let text = String::from_utf8_lossy(&bytes);
        let stat = Stat::parse(&text)
            .filter(|stat| stat.started_at == identity.started_at)
            .ok_or_else(|| io::Error::other("This process is no longer running."))?;
        if !can_end(identity.pid, stat.state, &path) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "This process cannot be ended here.",
            ));
        }
        Ok(Self(fd))
    }

    pub fn request_exit(self) -> io::Result<()> {
        let result = unsafe {
            libc::syscall(
                libc::SYS_pidfd_send_signal,
                self.0.as_raw_fd(),
                libc::SIGTERM,
                std::ptr::null::<libc::siginfo_t>(),
                0_u32,
            )
        };
        if result == -1 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;

    #[test]
    fn parses_proc_fields_and_excludes_guest_time() {
        let stat = Stat::parse(
            "42 (name ) here) S 1 2 3 4 5 6 7 8 9 10 14 15 16 17 18 19 20 21 220 23 24",
        )
        .unwrap();
        assert_eq!(stat.name, "name ) here");
        assert_eq!(stat.ticks, 29);
        assert_eq!(stat.started_at, 220);
        assert_eq!(stat.resident_pages, 24);
        let cpu = CpuTime::parse("cpu 1 2 3 4 5 6 7 8 9 10\ncpu0 0").unwrap();
        assert_eq!(cpu.total, 36);
        assert_eq!(cpu.idle, 9);
        let memory = Memory::parse("MemTotal: 1000 kB\nMemAvailable: 600 kB").unwrap();
        assert_eq!(memory.used, 400 * 1024);
        assert_eq!(memory.total, 1000 * 1024);
    }

    #[test]
    fn end_task_checks_identity_and_only_signals_the_selected_process() {
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let pid = child.id() as i32;
        let sample = Snapshot::read(None).unwrap();
        let process = &sample.processes[&pid];
        assert!(process.can_end);
        assert!(!sample.processes[&(std::process::id() as i32)].can_end);
        let stale = Identity {
            started_at: process.identity.started_at.wrapping_add(1),
            ..process.identity
        };
        assert!(EndTask::open(stale).is_err());
        EndTask::open(process.identity)
            .unwrap()
            .request_exit()
            .unwrap();
        assert_eq!(child.wait().unwrap().signal(), Some(libc::SIGTERM));
    }
}
