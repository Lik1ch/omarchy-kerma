#pragma once

#include <QString>

// Turns key presses into the names Hyprland binds take ("SUPER + SHIFT + K")
// and back into something readable. Printable keys are named from the
// physical key (the XKB keycode) as it reads on a US layout, which is what
// Hyprland resolves binds against, so a press made while the Ukrainian
// layout is active still records K rather than Л.
namespace Keys {
QString combo(int qtKey, int qtModifiers, quint32 nativeScanCode);
bool isModifier(int qtKey);
QString pretty(const QString &keys);
QString normalize(const QString &keys);
}
