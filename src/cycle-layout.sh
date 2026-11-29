# Cycles the active workspace through the layouts chosen in Kerma, the way
# Omarchy's omarchy-hyprland-workspace-layout-toggle cycles through all three.
# Arguments: <next|back> <mode>... (dwindle, scrolling, floating)

notify_layout() {
  local state="${XDG_STATE_HOME:-$HOME/.local/state}/omarchy/workspace-layout-notification"
  local last id
  [[ -r $state ]] && read -r last <"$state"
  if id=$(omarchy-notification-send -p -r "${last:-0}" -g 󱂬 "$1") && [[ $id =~ ^[0-9]+$ ]]; then
    mkdir -p "$(dirname "$state")" && printf '%s\n' "$id" >"$state"
  fi
}

DIRECTION=$1
shift
MODES=("$@")
(( ${#MODES[@]} >= 2 )) || exit 0

ACTIVE_WORKSPACE=$(hyprctl activeworkspace -j | jq -r '.id')
[[ $ACTIVE_WORKSPACE =~ ^[0-9]+$ ]] || exit 1
MODES_DIR="${XDG_STATE_HOME:-$HOME/.local/state}/omarchy/workspace-layouts"
MODE_FILE="$MODES_DIR/$ACTIVE_WORKSPACE.lua"
CURRENT_MODE=$(omarchy-hyprland-workspace-layout-current)

# A workspace on a layout outside the chosen set moves to the first one.
index=-1
for i in "${!MODES[@]}"; do
  [[ ${MODES[$i]} == "$CURRENT_MODE" ]] && index=$i
done
count=${#MODES[@]}
if (( index < 0 )); then
  NEW_MODE=${MODES[0]}
elif [[ $DIRECTION == "back" ]]; then
  NEW_MODE=${MODES[$(( (index + count - 1) % count ))]}
else
  NEW_MODE=${MODES[$(( (index + 1) % count ))]}
fi

APPLY="o.workspace_mode({ workspace = \"$ACTIVE_WORKSPACE\", mode = \"$NEW_MODE\" })"

case $NEW_MODE in
  dwindle) SET_MESSAGE=$(omarchy-i18n layout.workspaceTiling) ;;
  scrolling) SET_MESSAGE=$(omarchy-i18n layout.workspaceScrolling) ;;
  *) SET_MESSAGE=$(omarchy-i18n layout.workspaceFloating) ;;
esac

if ! hyprctl eval "$APPLY" >/dev/null 2>&1; then
  notify_layout "$(omarchy-i18n layout.needsReload)"
  exit 1
fi

# On the default layout a workspace goes back to following the default.
if [[ $NEW_MODE == "$(omarchy-hyprland-workspace-layout-default)" ]]; then
  rm -f "$MODE_FILE"
else
  mkdir -p "$MODES_DIR" && printf '%s\n' "$APPLY" >"$MODE_FILE"
fi
notify_layout "$SET_MESSAGE"

omarchy-shell -q omarchy.workspaces refresh
omarchy-shell -q omarchy.dock refresh

# The titlebar plugin only loads with the config, so the first floating
# workspace of a session needs a reload to bring it in.
if [[ $NEW_MODE == "floating" ]] && ! hyprctl plugin list -j 2>/dev/null | jq -e 'any(.[]?; .name == "hyprbars")' >/dev/null 2>&1; then
  omarchy-restart-hyprctl
fi
