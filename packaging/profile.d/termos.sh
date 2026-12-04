# termos: start termos after a normal login on the TTYs listed in
# /etc/termos/login-ttys (one per line, such as tty3), which
# `termos-service enable TTY` writes. Does nothing elsewhere: not
# on other TTYs, not over SSH, not for root, and not inside termos.
#
# bash, sh, dash and ksh read this through /etc/profile. zsh reads it
# through a line termos-service adds to the system zprofile, and fish has
# its own copy in fish's vendor_conf.d/termos.fish.
if [ -z "${TERMOS:-}" ] && [ -r /etc/termos/login-ttys ] && [ "$(id -u)" != 0 ] \
    && command -v termos >/dev/null 2>&1; then
    _termos_tty=$(tty 2>/dev/null) || _termos_tty=
    if [ -n "$_termos_tty" ] && grep -qx -- "${_termos_tty#/dev/}" /etc/termos/login-ttys; then
        unset _termos_tty
        # Quitting termos logs out, and the login prompt comes back.
        exec termos --session
    fi
    unset _termos_tty
fi
