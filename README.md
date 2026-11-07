# Character

AI-компаньон в «шторке» сверху экрана для рабочего стола COSMIC: следит за системой через D-Bus,
слушает обращения и выполняет ограниченный набор действий.
Подробнее — в [ARCHITECTURE.md](ARCHITECTURE.md), [CHARACTER.md](CHARACTER.md) и [DIAGRAMS.md](DIAGRAMS.md).

> **Статус: MVP-2 в работе.** Реализована layer-shell-шторка с реакциями на состояние сети
> через NetworkManager и голосовым циклом:
> push-to-talk, локальная транскрипция через Ollama, диалог и опциональное локальное
> озвучивание. Уведомления и исполнение действий пока не подключены.

## Структура

```text
apps/
  character/          исполняемый файл (bin)
  character-bevy-prototype/ экспериментальный Bevy + Wayland layer-shell рендерер
crates/               библиотеки (lib), по одной на компонент из ARCHITECTURE.md
packaging/appimage/   сборка AppImage (скрипт, .desktop, иконка)
.github/workflows/    CI и сборка AppImage
```

| Крейт | Роль (ARCHITECTURE.md, §2) | Состояние |
|---|---|---|
| `character-types` | общие типы: состояния FSM, эмоции, режимы приватности | есть |
| `character-core` | центральный демон: шина событий, FSM | правила переходов состояния сети |
| `character-actions` | allowlist-действия, уровни риска | манифест действия и уровни риска |
| `character-brain` | диалог и tool calling на [RIG](https://rig.rs/docs) | обёртка над агентом RIG, тесты на mock-модели |
| `character-ui` | шторка, рендер персонажа (libcosmic) | реакции на сеть, push-to-talk и диалог |
| `character-watch` | наблюдатель D-Bus (zbus) | NetworkManager: состояние подключения |
| `character-voice` | локальный STT/TTS и аудиозапись | ALSA → Ollama audio API (Gemma 4), Piper/PipeWire |
| `character-memory` | память, настройки, профиль | каркас |

## Разработка

Версия Rust — `stable` (`rust-toolchain.toml`); минимальная версия задана в `rust-version` (`Cargo.toml`)
и определяется требованиями RIG.

Для UI нужны системные библиотеки и заголовки:

```sh
# Arch Linux
sudo pacman -S --needed base-devel cmake wayland libxkbcommon fontconfig freetype2 expat
# Ubuntu 24.04
sudo apt-get install pkg-config cmake libwayland-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev libexpat1-dev
```

libcosmic закреплён на git-ревизии в корневом `Cargo.toml`; транзитивные зависимости — в `Cargo.lock`.
Используется программный рендерер tiny-skia: для статичного MVP не требуется Vulkan.

```sh
cargo run -p character --locked                 # шторка в Wayland/COSMIC
cargo run -p character --locked -- --headless    # прежнее ядро-заглушка без графики
cargo run -p character-bevy-prototype --locked  # экспериментальная 3D-сцена Bevy
cargo test --workspace --locked
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
```

Прототип Bevy изолирован от основного UI и проверяет прозрачную layer-shell-поверхность с
WGPU-рендерингом. Она расположена по центру верхнего края монитора, выбранного композитором;
имя монитора выводится в лог, если композитор его сообщает. Прототип не перехватывает
клавиатуру и клики; завершить его можно через Ctrl+C. Первые кадры могут появиться с задержкой
из-за компиляции шейдеров. Ручной выбор монитора и отдельная настройка HiDPI пока не реализованы.
Без аргументов он показывает куб; для VRM 1.0 можно указать свой файл:

```sh
cargo run -p character-bevy-prototype --locked -- --vrm /путь/к/модели.vrm
```

Для эксперимента с четвероногой Fen добавлена первая процедурная 3D-заготовка в формате GLB:

```sh
cargo run -p character-bevy-prototype --locked -- --glb apps/character-bevy-prototype/assets/fen-blockout.glb
```

Для сверки силуэта можно выбрать ракурс (`front`, `three-quarter`, `profile`) и сохранить
изображение только этой прозрачной поверхности:

```sh
cargo run -p character-bevy-prototype --locked -- --glb apps/character-bevy-prototype/assets/fen-blockout.glb --view three-quarter --capture /tmp/fen-three-quarter.png
```

С `--capture` прототип завершится после сохранения PNG.

Это пока блокинг, а не готовая художественная модель: части названы и доступны для
редактирования, но рига и анимаций ещё нет. Камера настроена на размеры этой заготовки;
другие GLB-модели могут потребовать другого кадрирования. Исходный генератор использует
только стандартную библиотеку Python; после изменения его параметров модель можно пересоздать
командой `python3 apps/character-bevy-prototype/tools/generate_fen.py`. Проверка генератора:
`python3 -m unittest discover -s apps/character-bevy-prototype/tools`.

Для первого опыта можно загрузить официальный образец (около 11 МБ):

```sh
mkdir -p apps/character-bevy-prototype/assets
curl -fL https://raw.githubusercontent.com/vrm-c/vrm-specification/94e82dd346fa6cf0337c4421728640e5252dd38e/samples/Seed-san/vrm/Seed-san.vrm -o apps/character-bevy-prototype/assets/Seed-san.vrm
echo '624d0d554bc205bbdc33e22a68a2c3c20edebb3e573011ead8878a65e5329b23  apps/character-bevy-prototype/assets/Seed-san.vrm' | sha256sum -c -
cargo run -p character-bevy-prototype --locked -- --vrm apps/character-bevy-prototype/assets/Seed-san.vrm
```

Seed-san © VirtualCast, Inc., без изменений, распространяется по
[VRM Public License 1.0](https://vrm.dev/en/licenses/1.0/) (включая отказ от гарантий);
[источник модели](https://github.com/vrm-c/vrm-specification/tree/master/samples/Seed-san).
Образец скачивается отдельно и не заменяет Fen. Сейчас модель показана в исходной позе:
анимации и перенос интерфейса в Bevy пока не подключены. Поддержка VRM экспериментальная;
например, некоторые эффекты выражений, изменяющие цвета и текстуры материалов, пока не работают.

### MVP-0: управление

Нужна Wayland-сессия с `zwlr_layer_shell_v1` (например, COSMIC). Обычное окно и X11-fallback
не создаются. Шторка появляется по центру сверху на активном мониторе, учитывает место,
занятое системной панелью, и не резервирует рабочую область.

- Нажмите язычок **Fen**, чтобы развернуть шторку.
- Шторка открывается по событию сети или вручную через язычок Fen. Реальные реакции на сеть
  описаны ниже; искусственных демонстрационных событий в обычном интерфейсе нет.
- **Свернуть** сворачивает шторку; **Выход** завершает приложение. Без взаимодействия шторка
  сворачивается через 12 секунд (с точностью таймера 250 мс). Пока указатель над ней,
  автосворачивание приостановлено; после ухода указателя отсчёт начинается заново.
- Клавиатурный фокус не захватывается. Запись звука начинается только при удержании кнопки
  микрофона. Для логов используйте `RUST_LOG=debug`; запуск из терминала можно завершить Ctrl+C / SIGTERM.

В MVP-0 IPC с ядром, приоритеты реальных событий,
fullscreen/DND и анимации относятся к следующим этапам. Размытие фона не требуется:
используется полупрозрачная панель и масштабируемые PNG-иллюстрации персонажа.

### MVP-1: сеть

`character-watch` подписывается на `StateChanged` NetworkManager и передаёт только
состояние «подключено/отключено»: имена сетей и другие свойства соединения не читаются.
Начальное состояние задаёт baseline без всплывающей реакции; эмоция и тултип появляются
только при смене состояния. Если NetworkManager или system D-Bus недоступны, ошибка
попадает в лог, а шторка продолжает работать.

Мониторинг уведомлений не включён: стандартный `org.freedesktop.Notifications` не даёт
стороннему клиенту подписываться на входящие уведомления. Низкий заряд также не входит
в текущий объём MVP-1.

### MVP-2: push-to-talk

Голосовой режим включён сразу; отдельного переключателя нет. Микрофон захватывает звук
только пока удерживается круглая кнопка, отпускание или уход курсора за её пределы
останавливает запись и отправляет её. Fen мягко «дышит» в открытой шторке; во время записи
вокруг него пульсируют звуковые волны, а во время транскрипции и ответа появляются точки
размышления. Распознанный текст отправляется только локальному Ollama;
вызовы инструментов и системные действия не подключены. В текущем диалоге хранится не более
восьми последних ходов, только в памяти процесса.

Для голосового ввода нужны `arecord` (ALSA utilities) и запущенный локальный Ollama; по умолчанию
используется `gemma4:e4b`, поддерживающая аудио. Ollama получает WAV напрямую через
`/v1/audio/transcriptions`, отдельная модель Whisper не нужна. Для озвучивания дополнительно
нужны Piper CLI, модель Piper и `pw-play` (PipeWire). Настройки задаются переменными окружения:

```sh
export CHARACTER_PIPER_MODEL="$HOME/.local/share/character/en_US-lessac-medium.onnx" # optional
export CHARACTER_OLLAMA_MODEL="gemma4:e4b" # optional; must support audio input
export CHARACTER_OLLAMA_URL="http://localhost:11434" # optional
```

Файл WAV создаётся с правами владельца `0600` в системном временном каталоге, отправляется
на настроенный endpoint Ollama и удаляется после транскрипции или при отмене записи. При
переопределении `CHARACTER_OLLAMA_URL` аудио отправляется именно этому серверу. Текст разговора
не сохраняется на диск и очищается при выходе. Если `CHARACTER_PIPER_MODEL` не задан, ответ
остаётся доступен текстом без озвучивания. Исполняемые файлы и модели не включены в AppImage.

## LLM: RIG

Диалог строится на [RIG](https://rig.rs/docs). `character_brain::Brain` оборачивает агента RIG:

- `Brain::new(model, preamble)` — любая completion-модель RIG;
- `Brain::ollama(&OllamaConfig, model, preamble)` — локальный Ollama (по умолчанию `http://localhost:11434`).

Локальные модели — по умолчанию, облако — опционально (ARCHITECTURE.md, §1 и §7). Тестам LLM не нужен:
они используют mock-модель RIG. Голосовой путь использует Ollama из `character-ui`; инструменты
голосового ввода/вывода и модели остаются внешними локальными зависимостями и в AppImage не включаются.

## AppImage

### Сборка

```sh
packaging/appimage/build.sh   # → dist/Character-<версия>-x86_64.AppImage
```

Один и тот же скрипт работает локально и в CI. Нужны перечисленные выше зависимости UI,
`cargo`, `curl`, `sha256sum`, `file`;
если есть `desktop-file-validate`, проверяется `.desktop`. Инструменты упаковки (linuxdeploy, appimagetool, type2-runtime)
скачиваются в `target/appimage/tools`; их версии и sha256 закреплены в начале скрипта — чтобы обновить, замените URL и хеш.

### Запуск на Arch + COSMIC

```sh
chmod +x Character-*-x86_64.AppImage   # артефакты Actions теряют бит исполнения
./Character-*-x86_64.AppImage
```

- Runtime статический: `libfuse2` не нужен, но для монтирования образа нужен `fuse3` (`sudo pacman -S fuse3`).
  Без FUSE: `./Character-*-x86_64.AppImage --appimage-extract-and-run`.
- Образ собирается на ubuntu-24.04 (glibc 2.39), Arch — rolling и новее, поэтому совместимость сохраняется.
- Если запуск из терминала внутри другого AppImage-приложения стартует «не тот» образ — выполните `unset TARGET_APPIMAGE`.
- Если AppImageLauncher перехватывает запуск для интеграции в меню, для прямого запуска
  используйте `APPIMAGELAUNCHER_DISABLE=1 ./Character-*-x86_64.AppImage`.
- Иконка `packaging/appimage/character.svg` — временная заглушка.
- Wayland и графические драйверы берутся из системы, а не из AppImage.
  В COSMIC нужные runtime-библиотеки уже установлены.

### GitHub Actions

| Workflow | Когда | Что делает |
|---|---|---|
| `ci.yml` | push в `main`, PR | `cargo fmt`, `clippy -D warnings`, тесты |
| `appimage.yml` | push в `main`, PR, теги `v*`, вручную | собирает AppImage, проверяет `--version` / `--help` в `archlinux:latest` с runtime-библиотеками UI, публикует артефакт `Character-AppImage` |

Релиз: тег `vX.Y.Z` должен совпадать с версией в `Cargo.toml` (`[workspace.package]`).
Workflow приложит AppImage к GitHub Release.

```sh
git tag v0.1.0 && git push origin v0.1.0
```

Smoke-test CI проверяет запуск CLI, но не отрисовку: работу шторки нужно проверять
в Wayland/COSMIC, в том числе на реальном Arch + COSMIC.

## Что дальше

Порядок — по [дорожной карте](ARCHITECTURE.md#9-дорожная-карта). Следующие части MVP-2 —
wake-word и проверка аудиоцикла; MVP-1 продолжается подключением дополнительных источников,
если для них найдётся безопасный публичный API. Безопасные действия и allowlist относятся
к последующим этапам и пока не подключены.
Также позже: разделение на процессы с D-Bus-интерфейсом `org.character.Core1` и AppStream metainfo (после выбора app-id).

## Лицензия

[MIT](LICENSE)
