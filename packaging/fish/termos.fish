# termos: the fish version of /etc/profile.d/termos.sh, which fish does
# not read. Starts termos after a normal login on the TTYs listed in
# /etc/termos/login-ttys (one per line, such as tty3), which
# `termos-service enable TTY` writes. Does nothing elsewhere: not on
# other TTYs, not over SSH, not for root, and not inside termos.
if status is-login; and not set -q TERMOS; and test -r /etc/termos/login-ttys
    and test (id -u) != 0; and command -sq termos
    set -l _termos_tty (tty 2>/dev/null | string replace -r '^/dev/' '')
    if test -n "$_termos_tty"; and grep -qx -- "$_termos_tty" /etc/termos/login-ttys
        # Quitting termos logs out, and the login prompt comes back.
        exec termos --session
    end
end
