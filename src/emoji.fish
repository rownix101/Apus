# Loaded by Apus in this fish process only. Keep custom user bindings intact.
if status is-interactive
    function __apus_delete_emoji --argument-names action
        if commandline --paging-mode; or commandline --search-mode; or test -n "$(commandline -s)"
            commandline -f $action
            return
        end

        set -l target (commandline -C)
        if test "$action" = delete-char
            set target (math $target + 1)
        end

        # Preserve embedded and trailing newlines. Only remove commandline's
        # output terminator, not whitespace typed by the user.
        set -l lines (string split -r -m 1 \n -- (commandline -b | string collect -N))
        set -l text "$lines[1]"
        for span in (string match -rna '(?=[\p{Extended_Pictographic}\p{Regional_Indicator}0-9#*])\X' -- "$text")
            set -l bounds (string split ' ' -- $span)
            if test $bounds[1] -gt $target
                break
            end
            if test $bounds[2] -lt 2; or test $target -ge (math $bounds[1] + $bounds[2])
                continue
            end
            set -l start (math $bounds[1] - 1)
            set -l after (math $bounds[1] + $bounds[2])
            set -l left (string split -r -m 1 \n -- (string sub -l $start -- "$text" | string collect -N))
            set -l right (string split -r -m 1 \n -- (string sub -s $after -- "$text" | string collect -N))
            commandline -r -- "$left[1]$right[1]"
            commandline -C $start
            return
        end
        commandline -f $action
    end

    # fish can reload presets after -C. Plugins also install user bindings
    # at the prompt. Only replace the native action in known binding shapes.
    function __apus_bind_emoji --on-event fish_prompt
        set -l before '_autopair_dispatch set_line'
        set -l after '_autopair_dispatch deletion'
        for mode in default insert
            set -l flags ''
            if test $mode = insert
                set flags ' -M insert'
            end
            for key in backspace delete
                set -l action backward-delete-char
                if test $key = delete
                    set action delete-char
                end
                set -l handler "__apus_delete_emoji $action"
                if bind --preset -M $mode $key 2>/dev/null | string match -q -- "bind --preset$flags $key $action"
                    bind --preset -M $mode $key "$handler"
                end
                if bind --user -M $mode $key 2>/dev/null | string match -q -- "bind$flags $key '$before' $action '$after'"
                    bind --user -M $mode $key "$before" "$handler" "$after"
                end
            end
        end
    end
end

if status is-interactive; and set -q APUS_EXE
    function apus
        "$APUS_EXE" $argv
    end
    function __apus_complete
        set -l words (commandline -opc)
        "$APUS_EXE" --apus-complete $words[2..-1]
    end
    complete -c apus -f -a '(__apus_complete)'
end
