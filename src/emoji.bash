# Sourced from PROMPT_COMMAND after the user's interactive startup files.
[[ $- == *i* && ! ${__apus_bound-} ]] || return 0
__apus_bound=1
# Avoid Readline moving an inverse-video copy across physical wrap boundaries.
if [[ $(bind -v) == *"set enable-active-region on"* ]]; then
    bind 'set enable-active-region off'
fi

__apus_delete() {
    local start=$READLINE_POINT end=$READLINE_POINT
    if [[ $1 == back ]]; then
        (( start > 0 )) || return 0
        (( --start ))
    else
        (( end < ${#READLINE_LINE} )) || return 0
        (( ++end ))
    fi
    local span
    if [[ $READLINE_LINE == *[![:ascii:]]* ]]; then
        span=$(printf %s "$READLINE_LINE" | "$APUS_EXE" --grapheme-span "$start") || return
        start=${span% *}
        end=${span#* }
    fi
    READLINE_LINE=${READLINE_LINE:0:start}${READLINE_LINE:end}
    READLINE_POINT=$start
}

# Readline otherwise restores the tty erase character at every prompt.
if bind -p | command grep -Fx '"\C-?": backward-delete-char' >/dev/null; then
    bind 'set bind-tty-special-chars off'
    bind -x '"\C-?": __apus_delete back'
fi
if bind -p | command grep -Fx '"\e[3~": delete-char' >/dev/null; then
    bind -x '"\e[3~": __apus_delete forward'
fi

function apus { "$APUS_EXE" "$@"; }
__apus_complete() {
    local choices
    choices=$("$APUS_EXE" --apus-complete "${COMP_WORDS[@]:1:COMP_CWORD-1}")
    COMPREPLY=()
    local word
    for word in $choices; do
        [[ $word == "${COMP_WORDS[COMP_CWORD]}"* ]] && COMPREPLY+=("$word")
    done
    return 0
}
complete -F __apus_complete apus
