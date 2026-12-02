# Cmusic

Терминальный Hi-Res аудиоплеер для Windows и Linux. Форк проекта
[music-cli](https://github.com/noobsera13-hash/music-cli) с плоской библиотекой,
статистикой прослушиваний и исправлениями YouTube-воспроизведения.

## Возможности

- Локальное воспроизведение FLAC, WAV, ALAC, MP3, OGG, Opus, AAC/M4A.
- WASAPI Shared / Exclusive на Windows, ALSA / PipeWire / PulseAudio на Linux.
- **Плоская библиотека:** все треки из вложенных папок видны сразу одним списком.
  Структура `Артист/Альбом/Диск/трек` используется для подстановки исполнителя и
  альбома, если их нет в тегах.
- Сортировка по артисту, названию, альбому, дате добавления, длительности и качеству.
  По дате — сначала самые новые.
- Вкладка **«4 топ»** — самые прослушиваемые треки. Счётчик сохраняется между запусками.
- **Случайное воспроизведение** текущего списка по `X`; режим shuffle по `Z`.
- ASCII-обложки, FFT-визуализатор, режим Zen с текстом песен.
- Интернет-радио и YouTube Music через `yt-dlp`.
- Горячие клавиши работают в русской раскладке по физическим клавишам.
- `Ctrl+V` / `Ctrl+Shift+V` — вставка из системного буфера обмена.
- Защита от устаревших YouTube-запросов: играет только последний выбранный трек.

## Сборка

### Windows

Требования: Windows 10+, Rust stable, Git.

```powershell
git clone https://github.com/ZvenCore/Cmusic.git
cd Cmusic
cargo build --release --locked

New-Item -ItemType Directory -Force .\bin | Out-Null
Copy-Item .\target\release\term-player.exe .\bin\music.exe
```

Добавь `C:\путь\к\Cmusic\bin` в `PATH` и открой новый терминал.

### Linux

Нужны Rust, `pkg-config` и заголовки ALSA.

```sh
# Debian / Ubuntu
sudo apt install libasound2-dev pkg-config

# Fedora
sudo dnf install alsa-lib-devel pkgconf-pkg-config

cargo build --release --locked
cp target/release/term-player ~/.local/bin/music
```

## Запуск

```powershell
music
music "D:\Music"
```

Если запустить `music` внутри папки с музыкой, плеер откроет её сразу.

## Горячие клавиши

| Клавиша | Действие |
|---|---|
| `Space` | Пауза / продолжить |
| `←` / `→` | Перемотка −10 с / +10 с |
| `N` / `P` | Следующий / предыдущий трек |
| `Enter` | Воспроизвести выбранное |
| `↑` / `↓`, `J` / `K` | Навигация по списку |
| `/` | Поиск |
| `Ctrl+V` | Вставить из буфера обмена |
| `S` / `Shift+S` | Сменить сортировку / направление |
| `X` | Случайное воспроизведение списка |
| `Z` / `R` | Shuffle / повтор |
| `Tab` / `F` | Режим Zen |
| `L` | Раскладка Zen |
| `V` / `G` / `E` | Обложка / ascii-hd / визуализатор |
| `1` / `2` / `3` / `4` | Локальные / YouTube / Радио / Топ |
| `D` / `B` / `I` | Скачать YouTube / ★ радио / установить `yt-dlp` |
| `O` | Настройки |
| `?` | Справка |
| `Q` | Выход |

Горячие клавиши работают и в русской раскладке. Русский текст в поиске и путях
вводится как обычно.

## Данные и YouTube

- Windows: настройки в `%LOCALAPPDATA%\term-player`.
- Linux: настройки в `~/.config/term-player`.
- `yt-dlp` не входит в репозиторий. Плеер может скачать официальный бинарник с
  GitHub только после явного нажатия `I`.
- Для YouTube-авторизации можно положить `cookies.txt` рядом с бинарником или в
  папку настроек. Cookies не отправляются никуда, кроме YouTube.
- Скачивание и стриминг YouTube зависят от актуальности `yt-dlp` и правил YouTube.

## Лицензия и благодарности

Проект распространяется по лицензии MIT. Оригинальный проект:
[noobsera13-hash/music-cli](https://github.com/noobsera13-hash/music-cli).

Оригинальный copyright и текст `LICENSE` сохраняются. Изменения этого форка
принадлежат их авторам.
