		db_settitle localechooser/title/location
		if [ "$use_lang" ]; then
			db_unregister "$tpl_shortlist" || true
			db_register "$tpl_shortlist/$use_lang" "$tpl_shortlist"
		fi
		db_get "$tpl_di_country"
		current_country=$RET
		db_fget "$tpl_di_country" seen
		if [ "$RET" = true ] && [ -n "$current_country" ]; then
			COUNTRYCODE=$current_country
			STATE=24
			continue
		fi
		if [ -z "$current_country" ]; then
			current_country=$DEFAULT_COUNTRY
		fi

		# Collect Debian's translated names and ISO codes, then sort
		# them together so the labels and stored values stay aligned.
		db_metaget "$tpl_continentlist" Choices-C
		continents=$RET
		choices=$(while [ -n "$continents" ]; do
			continent=${continents%%,*}
			continents=${continents#"$continent"}
			continents=${continents#, }
			country_template="$tpl_countrylist/$(printf '%s' "$continent" | tr ' ' '_')"
			db_metaget "$country_template" Choices-C
			codes=$RET
			db_metaget "$country_template" Choices
			names=$(printf '%s\n' "$RET" | sed 's/\\,/#%#/g')
			while [ -n "$codes" ]; do
				code=${codes%%,*}
				name=${names%%,*}
				printf '%s\t%s\n' "$name" "$code"
				codes=${codes#"$code"}
				codes=${codes#, }
				names=${names#"$name"}
				names=${names#, }
			done
		done | sort)
		codes=$(printf '%s\n' "$choices" | cut -f2 | sed ':a;N;$!ba;s/\n/, /g')
		names=$(printf '%s\n' "$choices" | cut -f1 | sed ':a;N;$!ba;s/\n/, /g;s/#%#/\\,/g')
		db_subst vantage-installer/country CODES "$codes"
		db_subst vantage-installer/country NAMES "$names"
		db_subst vantage-installer/country TITLE "$ctxt1"
		if ! printf '%s\n' "$choices" | cut -f2 | grep -Fxq "$current_country"; then
			current_country=${codes%%,*}
		fi
		db_set vantage-installer/country "$current_country"
		db_fset vantage-installer/country seen false
		db_input critical vantage-installer/country || [ $? -eq 30 ]
		;;

	   21)	# Save the selection and continue to Debian's locale handling
		db_get vantage-installer/country
		COUNTRYCODE=$RET
		STATE=24
		continue
		;;
