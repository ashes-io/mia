# Sourced by the drive scripts: a virtual X11 desktop with a Chinese input method.
# Usage: start_app <output directory> <command...>; sets $window and $app_pid.
export DISPLAY=:99 XDG_RUNTIME_DIR LANG=C.UTF-8 XMODIFIERS=@im=fcitx SPIKE_FRAMES=1
export RUST_LOG=${RUST_LOG:-error,gpui_renderer_wgpu=info,gpui_platform_linux=info}
XDG_RUNTIME_DIR=$(mktemp -d)
trap 'kill $(jobs -p) 2>/dev/null || true' EXIT

start_app() {
    out=$1
    shift
    mkdir -p "$out"
    Xvfb "$DISPLAY" -screen 0 1440x900x24 -nolisten tcp -noreset 2> /dev/null &
    for _ in {1..100}; do xdpyinfo > /dev/null 2>&1 && break; sleep 0.1; done
    openbox --sm-disable 2> /dev/null &

    mkdir -p ~/.config/fcitx5
    printf '%s\n' '[Groups/0]' Name=Default 'Default Layout=us' DefaultIM=pinyin \
        '[Groups/0/Items/0]' Name=keyboard-us '[Groups/0/Items/1]' Name=pinyin \
        '[GroupOrder]' 0=Default > ~/.config/fcitx5/profile
    eval "$(dbus-launch --sh-syntax)"
    fcitx5 --disable=wayland,waylandim > "$out/fcitx5.log" 2>&1 &
    for _ in {1..100}; do fcitx5-remote > /dev/null 2>&1 && break; sleep 0.1; done

    local started
    started=$(date +%s%3N)
    : > "$out/app.log" # Appended to, so the scripts can add their own marks.
    "$@" >> "$out/app.log" 2>&1 &
    app_pid=$!
    # Polling, because `xdotool search --sync` aborts when another window vanishes mid-search.
    for _ in {1..600}; do
        window=$(xdotool search --onlyvisible --class gui-spike 2> /dev/null | head -1 || true)
        [[ -n "$window" ]] && break
        kill -0 "$app_pid" || { cat "$out/app.log"; exit 1; }
        sleep 0.05
    done
    echo "window mapped after $(($(date +%s%3N) - started)) ms"
    xdotool windowactivate --sync "$window"
    sleep 4
}

shot() { import -window root "$out/$1.png"; }
point() { xdotool mousemove --window "$window" "$1" "$2"; }
click() { point "$1" "$2"; xdotool click 1; sleep 0.4; }
