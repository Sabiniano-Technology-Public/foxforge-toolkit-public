#!/bin/sh
set -eu

case "${1:-}" in
    /*) test -x "$1" ;;
    *) echo "Expected an absolute path to the FoxForge executable" >&2; exit 64 ;;
esac
root=$(CDPATH= cd "$(dirname "$0")/.." && pwd)
sandbox=$(mktemp -d)
trap 'rm -rf "$sandbox"' EXIT
mkdir "$sandbox/bin"
ln -s "$1" "$sandbox/bin/foxforge"
remote="$sandbox/remote.git"
work="$sandbox/work"

# Ignore inherited Git configuration and permit only local file transport.
local_git() {
    env -i HOME="$sandbox" PATH="$sandbox/bin:$PATH" GIT_CONFIG_NOSYSTEM=1 \
        GIT_ALLOW_PROTOCOL=file git -c user.name=Test -c user.email=test@example.invalid "$@"
}

reject_push() {
    if local_git -C "$work" push -q "$remote" "$@" >"$sandbox/output" 2>&1; then
        echo "Unexpectedly allowed a push to main" >&2
        exit 1
    fi
    grep -q '"reason":"protected_main"' "$sandbox/output"
    echo "Guard refused the protected update."
}

# Seed a non-current main so even deletion would succeed without the hook.
local_git init -q --bare -b placeholder "$remote"
local_git init -q -b feature "$work"
local_git -C "$work" commit -q --allow-empty -m initial
local_git -C "$work" commit -q --allow-empty -m base
base=$(local_git -C "$work" rev-parse HEAD)
local_git -C "$work" push -q "$remote" HEAD:refs/heads/main
cp "$root/hooks/pre-push" "$work/.git/hooks/pre-push"
chmod +x "$work/.git/hooks/pre-push"
local_git -C "$work" commit -q --allow-empty -m change
local_git -C "$work" push -q "$remote" feature
test "$(local_git -C "$remote" rev-parse refs/heads/feature)" = "$(local_git -C "$work" rev-parse HEAD)"
reject_push HEAD:refs/heads/main
reject_push +HEAD~2:refs/heads/main
reject_push HEAD:refs/tags/extra HEAD:refs/heads/main
reject_push :refs/heads/main
test "$(local_git -C "$remote" rev-parse refs/heads/main)" = "$base"
test -z "$(local_git -C "$remote" tag --list)"
