# Керма (Kerma) — налаштування Omarchy

![«Керма»: вибір макета вікон](preview.png)

> **English summary.** Kerma is a settings app for [Omarchy](https://omarchy.org) in all 50 languages Omarchy supports — it follows the Omarchy language live, or you pick one under System › Language, and Arabic, Hebrew, Persian and Urdu read right to left: key bindings (view, rebind, disable, add), displays (drag to arrange, live preview with automatic rollback), window layouts (pick one style for every workspace and choose which layouts Super + L cycles through), appearance, keyboard and mouse, sound, security (password, fingerprint enrollment, FIDO2, firewall, SSH, disk encryption) and system. Hyprland changes go to `~/.config/hypr/kerma.lua`, loaded last, so your own files are never rewritten. Shipped as an Omarchy plugin that builds the Qt app on enable.

## Встановлення

```sh
omarchy plugin add https://github.com/Lik1ch/omarchy-kerma.git --enable
```

Після ввімкнення плагін сам збирає застосунок (близько хвилини) і встановлює
його лише для вас, у `~/.local`, без пароля. Коли все готово, з'явиться
сповіщення, а в меню застосунків (Super + Space) — «Налаштування (Керма)».
Якщо бракує інструментів збирання, сповіщення запропонує встановити їх у
терміналі.

Залежності: `qt6-base`, `qt6-declarative`, `qt6-wayland`, `gcc`, `make`, `lua`,
`jq` (усі з офіційних репозиторіїв Arch; більшість уже є в Omarchy), а також
`pactl`, `fprintd`, `ufw` для відповідних розділів.

## Видалення

```sh
~/.local/share/kerma/uninstall          # прибрати застосунок, залишити зроблені налаштування
~/.local/share/kerma/uninstall --reset  # також повернути все до ваших файлів
omarchy plugin remove io.github.lik1ch.kerma
```

`--reset` видаляє `~/.config/hypr/kerma.lua` і рядок `require("hypr.kerma")`
з `hyprland.lua` (з резервною копією). Super + L у будь-якому разі
повертається до стандартної поведінки Omarchy.

## Що вміє

![Розділ «Вигляд»: тема, шрифт, відступи та рамки вікон](docs/screenshot.png)

Одне вікно для того, що інакше доводиться правити руками в
`~/.config/hypr/*.lua`, у кольорах поточної теми Omarchy.

**50 мов.** «Керма» говорить усіма мовами Omarchy і сама перемикається, коли
ви змінюєте мову в Omarchy. У «Система › Мова» можна вибрати для застосунку
окрему мову або «Як в Omarchy». Арабська, іврит, фарсі й урду — справа наліво.
Описи комбінацій клавіш беруться з перекладів самого Omarchy.

| Розділ | Що там є |
| --- | --- |
| Комбінації клавіш | Усі прив'язки Hyprland і Omarchy (з описами українською), пошук, зміна клавіш, вимкнення, нові комбінації з власною командою, попередження про зайняті комбінації |
| Монітори | Розташування перетягуванням із прилипанням до країв, роздільність і частота, масштаб, поворот, увімкнення/вимкнення; зміна застосовується наживо й відкочується сама через 15 с, якщо її не підтвердити |
| Макет вікон | Один стиль для всіх робочих просторів: плитка (поділ навпіл), прокрутка (нове вікно — нова колонка), вільні вікна як у Windows; робочі простори з власним макетом; вибір макетів, між якими перемикає Super + L (наприклад, лише прокрутка і вільні вікна); параметри плитки й прокрутки |
| Вигляд | Тема, шрифт, шпалери, відступи, рамка, заокруглення, прозорість, затемнення, розмиття, тіні, анімації |
| Клавіатура і миша | Розкладки та їх порядок, клавіші перемикання, повтор клавіш, Num Lock, чутливість і прискорення миші, сенсорна панель |
| Звук | Пристрої виведення та мікрофони, гучність, вимкнення звуку |
| Безпека | Зміна пароля, запис і видалення відбитків пальців, відбиток для sudo і екрана блокування, ключ FIDO2, sudo без пароля, SSH-сервер, фаєрвол, шифрування диска, Secure Boot, хто зараз використовує мікрофон і камеру, Bluetooth, сповіщення про збої, очищення недавніх файлів |
| Система | Профіль живлення, заставка й блокування, нічне світло, «Не турбувати», мова Omarchy, оновлення |

## Як це працює

- Параметри Hyprland, монітори й комбінації клавіш записуються в
  `~/.config/hypr/kerma.lua`, який підключається **останнім** у
  `~/.config/hypr/hyprland.lua` (один рядок `require("hypr.kerma")`,
  доданий з резервною копією). Ваші `bindings.lua`, `monitors.lua` тощо
  не змінюються.
- Після кожного запису Hyprland перезавантажує конфіг; якщо він повідомляє
  про нову помилку, зміну скасовано, а старий файл повернуто.
- Біля кожного зміненого параметра є ↺ — повернути значення з ваших файлів.
- Розкладки пишуться у `~/.config/omarchy/keyboard-layouts`, як це робить
  сам Omarchy; тема, шрифт, живлення, мова — через команди `omarchy`.
- Дії, задані функціями Lua (наприклад, ваші універсальні копіювання/вставлення),
  можна вимкнути, але не перенести на інші клавіші: їхній код не можна
  відтворити з конфігу.

## Клавіші

| Клавіші | Дія |
| --- | --- |
| Alt + 1…8 | Перейти до розділу |
| Ctrl + PgUp / PgDn | Попередній / наступний розділ |
| Ctrl + F | Пошук комбінацій |
| Ctrl + N | Нова комбінація |
| Ctrl + R | Оновити дані |
| F1 | Підказка |
| Ctrl + Q | Вийти |

## З командного рядка

```sh
kerma keys                       # відкрити одразу потрібний розділ
kerma get general:gaps_in
kerma set general:gaps_in 8
kerma reset general:gaps_in
kerma bindings | jq '.[0]'
```

## Переклади

Рядки в коді англійською (`qsTr("…")` у QML, `T("…")` у C++), переклади —
`src/i18n/<код>.json`. `tools/i18n.py keys` збирає список рядків,
`tools/i18n.py check` перевіряє, що кожна мова має всі рядки з тими самими
`%1`, `tools/i18n.py desktop` оновлює назви в `kerma.desktop`. Виправлення
перекладів вітаються.

## Збирання з коду

```sh
bin/build      # build/kerma
bin/test       # тести
bin/install       # системний пакет через makepkg -fsi (потрібен пароль)
bin/install-user  # лише для вас, у ~/.local, без пароля
```
