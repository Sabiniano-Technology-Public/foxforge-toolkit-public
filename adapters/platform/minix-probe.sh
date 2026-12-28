#!/bin/sh
# A native MINIX 3 probe for hosts without a Rust target. No temporary files.
set -eu
[ "$#" -eq 0 ] || exit 64
case "$(uname -s)" in
    Minix|MINIX) ;;
    *) exit 64 ;;
esac
case "$(uname -r)" in
    3.*) ;;
    *) exit 64 ;;
esac

# The child must receive the complete request over a pipe, then reply over
# the command substitution pipe. Check its status and response independently.
request="runtime-$$"
reply=$(
    printf '%s\n' "$request" | (
        IFS= read -r line || exit 1
        [ "$line" = "$request" ] || exit 1
        printf 'received-%s\n' "$line"
    )
) || exit 1
[ "$reply" = "received-$request" ] || exit 1
printf '%s\n' 'MINIX3 runtime=ok pipe=ok'
