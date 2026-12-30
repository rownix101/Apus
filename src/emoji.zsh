# Restore the user's startup directory before loading their own files.
if [[ -n ${APUS_ZDOTDIR-} ]]; then
    export ZDOTDIR=$APUS_ZDOTDIR
else
    unset ZDOTDIR
fi
[[ -r ${ZDOTDIR-$HOME}/.zshenv ]] && source "${ZDOTDIR-$HOME}/.zshenv"
[[ -o interactive ]] || return 0

__apus_delete() {
    local -i pos=$CURSOR
    [[ $WIDGET == __apus_back ]] && (( --pos ))
    local span
    if (( pos >= 0 && pos < ${#BUFFER} )) && [[ $BUFFER == *[^[:ascii:]]* ]]; then
        span=$(print -rn -- "$BUFFER" | "$APUS_EXE" --grapheme-span "$pos") || return
        local -i first=${span% *} last=${span#* }
        if (( last - first > 1 )); then
            BUFFER[first+1,last]=
            CURSOR=$first
            return
        fi
    fi
    if [[ $WIDGET == __apus_back ]]; then
        zle backward-delete-char
    else
        zle delete-char
    fi
}

function apus { "$APUS_EXE" "$@"; }

__apus_complete() {
    local -a choices
    choices=( "${(@f)$("$APUS_EXE" --apus-complete "${(@)words[2,CURRENT-1]}")}" )
    compadd -- "${choices[@]}"
}

__apus_legacy_complete() {
    local -a words
    local CURRENT
    read -Ac words
    read -cn CURRENT
    reply=( "${(@f)$("$APUS_EXE" --apus-complete "${(@)words[2,CURRENT-1]}")}" )
}

__apus_bind() {
    if (( $+functions[compdef] )); then
        compdef __apus_complete apus
    else
        compctl -K __apus_legacy_complete apus
    fi
    # Display joiners and variation selectors as Unicode, not <200d>/<fe0f>.
    setopt combiningchars
    zle -N __apus_back __apus_delete
    zle -N __apus_forward __apus_delete
    local map
    for map in emacs viins; do
        case $(bindkey -M $map '^?') in
            *' backward-delete-char'|*' vi-backward-delete-char') bindkey -M $map '^?' __apus_back ;;
        esac
        case $(bindkey -M $map '^[[3~') in
            *' delete-char'|*' undefined-key') bindkey -M $map '^[[3~' __apus_forward ;;
        esac
    done
    add-zsh-hook -d precmd __apus_bind
}
autoload -Uz add-zsh-hook
add-zsh-hook precmd __apus_bind
