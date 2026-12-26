# TuneStrip

A small music player that lives on your Windows taskbar. Works with Spotify, YouTube Music and SoundCloud.

![TuneStrip playing Never Gonna Give You Up](docs/rickroll.png)

![TuneStrip in the glass style](docs/bar.png)

![TuneStrip in the plain style](docs/plain.png)

[Русская версия ниже](#tunestrip-на-русском)

## What it does

- Shows the track, artist, cover, time and volume, with play / pause, next, previous and seek.
- Attaches to the taskbar on any side of the screen and hides together with it, or floats anywhere you like.
- Takes its color from the album cover, or uses the color you choose.
- Lets you change the size of the bar and the size of the text separately, the style, blur and transparency.
- Can follow several players: the bar shows the one that is playing.
- English and Russian.

## Games and full screen video

The bar never covers a game or a full screen video. When something opens in full screen:

- **Two or more screens:** the bar moves to the next free screen. If that one is also in full screen, it goes to the third, and so on.
- **One screen, or all screens are busy:** the bar hides.

When you close the full screen window, the bar returns to its place.

If the bar is attached to the taskbar, it can only move to screens that have a taskbar. In Windows, turn on **Settings → Personalization → Taskbar → Taskbar behaviors → Show my taskbar on all displays**.

## Install

> **Want to use it with Spotify?** First install Spotify from the official site, [spotify.com/download](https://www.spotify.com/download/windows/), and log in. The Microsoft Store version does not work. Details are in [Setting up Spotify](#setting-up-spotify).

1. Download `TuneStrip_Setup.exe` from the **Releases** page and open it.
2. Windows may show a blue "Windows protected your PC" window, because the file has no paid signature. Press **More info**, then **Run anyway**.
3. Choose where you listen to music and press **Install**.

Right click the bar for the menu and settings.

To remove it, use **Settings → Apps → Installed apps → TuneStrip** in Windows.

Made for Windows 10 and 11, 64-bit. Tested on Windows 11.

<p>
  <img src="docs/setup.png" width="320" alt="Installer">
  <img src="docs/settings.png" width="260" alt="Settings">
  <img src="docs/vertical.png" width="60" alt="Vertical bar">
</p>

## Why does Windows show a warning?

On the first start you may see "Windows protected your PC". This is Microsoft SmartScreen. It appears for new programs that have no paid digital signature and that few people have downloaded yet. The message means that Windows does not know the program. It does not mean that a virus was found.

- To continue, press **More info**, then **Run anyway**.
- Download TuneStrip only from the **Releases** page of this repository.
- You do not have to take our word for it: TuneStrip is written in [Rust](https://www.rust-lang.org), all of its code is here, and you can [build it yourself](#build-it-yourself).

If your antivirus names a specific threat, do not run the file. Open an issue on this page and tell us what it says.

## Setting up Spotify

1. If you have Spotify from the Microsoft Store, uninstall it first.
2. Download Spotify from the official site, [spotify.com/download](https://www.spotify.com/download/windows/), install it and log in. You can skip this step: TuneStrip downloads Spotify itself if it is missing.
3. Open `TuneStrip_Setup.exe`, choose **Spotify** and press **Install**. Spicetify is downloaded and connected automatically. Spotify may restart.
4. If you prefer to install Spicetify yourself, follow the instructions on [spicetify.app](https://spicetify.app) before step 3. TuneStrip will use the one you have.

If the bar loses Spotify after a Spotify update, right click the bar and choose **Repair link to Spotify**.

## Please read before you choose Spotify

- For Spotify, the installer downloads [Spicetify](https://github.com/spicetify/cli) from its official GitHub page. Spicetify is an unofficial tool that **modifies the Spotify desktop app**.
- Spotify's [user guidelines](https://www.spotify.com/us/legal/user-guidelines/) do not allow modifying the app and mention that accounts can be suspended for breaking them. **You use this option at your own risk.**
- Spotify from the Microsoft Store is not supported. If Spotify is not installed, the installer downloads it from Spotify's own server.

YouTube Music and SoundCloud need nothing extra. TuneStrip gets the track from Windows itself, the same way media keys do.

## Good to know

- With YouTube Music and SoundCloud the volume slider changes the volume of the whole browser in the Windows mixer. The slider on the site does not move.
- Firefox reports only one player at a time, so a video playing in another tab can hide the music from the bar.
- SoundCloud support has not been fully tested yet.

## Privacy

TuneStrip has no accounts, ads or analytics. Settings are kept in `.tunestrip.json` in your user folder. It goes online only to download Spicetify and Spotify during installation, and to load Spotify album covers. The Spotify extension talks to the bar only inside your computer, at `127.0.0.1:8787`.

## Build it yourself

You need [Rust](https://rustup.rs) and Python with Pillow (`pip install pillow`).

```powershell
.\build.ps1        # makes TuneStrip_Setup.exe
.\build.ps1 test   # runs the tests
```

## Using and changing the code

The full source code is here. You are welcome to study it, improve it and share your own version.

- The license requires you to keep the copyright notice and the license text in every copy.
- Please say that your version is based on TuneStrip, link to this page and describe what you changed.
- Please do not present the original idea and work as your own.

## License

TuneStrip was created by **pipojups** and is released under the [MIT license](LICENSE). Licenses of the libraries inside are in [THIRD_PARTY_LICENSES.txt](THIRD_PARTY_LICENSES.txt).

TuneStrip is an independent project. It is not made, approved or sponsored by Spotify, YouTube, Google, SoundCloud or Spicetify. Their names are trademarks of their owners and are used here only to say what the program works with.

---

# TuneStrip на русском

Маленький музыкальный плеер на панели задач Windows. Работает со Spotify, YouTube Music и SoundCloud.

## Что умеет

- Показывает песню, артиста, обложку, время и громкость. Есть пауза, следующий и предыдущий трек, перемотка.
- Крепится к панели задач с любой стороны экрана и прячется вместе с ней или стоит отдельно, где удобно.
- Берёт цвет из обложки или тот, который выберешь сам.
- Размер полоски и размер текста меняются отдельно. Можно настроить стиль, размытие и прозрачность.
- Можно включить несколько плееров: полоска покажет тот, что играет.
- Английский и русский языки.

## Игры и видео на весь экран

Полоска не закрывает игру или видео. Когда что-то открывается на весь экран:

- **Два экрана или больше:** полоска переходит на свободный экран. Если и там что-то открыто на весь экран, она уходит на третий и так далее.
- **Один экран или заняты все:** полоска прячется.

Закроешь полный экран, и она вернётся на своё место.

Если полоска закреплена на панели задач, она переходит только на экраны, где эта панель есть. Включается это в Windows: **Параметры → Персонализация → Панель задач → Поведение панели задач → Показывать мою панель задач на всех дисплеях**.

## Как установить

> **Хочешь слушать через Spotify?** Сначала установи Spotify с официального сайта [spotify.com/download](https://www.spotify.com/download/windows/) и войди в аккаунт. Версия из Microsoft Store не подходит. Подробнее в разделе [«Как подключить Spotify»](#как-подключить-spotify).

1. Скачай `TuneStrip_Setup.exe` на странице **Releases** и открой.
2. Windows может показать синее окно «Защитила ваш компьютер», потому что у файла нет платной подписи. Нажми **Подробнее**, затем **Выполнить в любом случае**.
3. Выбери, где слушаешь музыку, и нажми **Install**.

Меню и настройки открываются правым кликом по полоске. Русский язык включается внизу настроек.

Удалить можно через **Параметры → Приложения → Установленные приложения → TuneStrip**.

Программа сделана для 64-битных Windows 10 и 11, проверена на Windows 11.

## Почему Windows показывает предупреждение

При первом запуске может появиться окно «Система Windows защитила ваш компьютер». Это фильтр Microsoft SmartScreen. Он срабатывает на новые программы без платной цифровой подписи, которые пока мало кто скачал. Окно значит, что Windows не знает эту программу, а не то, что в ней нашли вирус.

- Чтобы продолжить, нажми **Подробнее**, затем **Выполнить в любом случае**.
- Скачивай TuneStrip только со страницы **Releases** этого проекта.
- Верить на слово не нужно: TuneStrip написан на языке [Rust](https://www.rust-lang.org), весь его код лежит здесь, и программу можно собрать самому.

Если антивирус называет конкретную угрозу, не запускай файл. Напиши об этом в разделе **Issues** на этой странице.

## Как подключить Spotify

1. Если стоит Spotify из Microsoft Store, сначала удали его.
2. Скачай Spotify с официального сайта [spotify.com/download](https://www.spotify.com/download/windows/), установи и войди в свой аккаунт. Этот шаг можно пропустить: если Spotify нет, TuneStrip скачает его сам.
3. Открой `TuneStrip_Setup.exe`, выбери **Spotify** и нажми **Install**. Spicetify скачается и подключится сам. Spotify может перезапуститься.
4. Если хочешь поставить Spicetify сам, сделай это до третьего шага по инструкции на [spicetify.app](https://spicetify.app). TuneStrip возьмёт уже установленный.

Если после обновления Spotify полоска его потеряла, нажми на неё правой кнопкой и выбери **«Починить связь со Spotify»**.

## Прочитай, если выбираешь Spotify

- Для Spotify установщик скачивает [Spicetify](https://github.com/spicetify/cli) с его официальной страницы на GitHub. Это неофициальная программа, она **изменяет приложение Spotify**.
- [Правила Spotify](https://www.spotify.com/us/legal/user-guidelines/) не разрешают изменять приложение, и за нарушение могут заблокировать аккаунт. **Этот вариант ты выбираешь на свой риск.**
- Spotify из Microsoft Store не подходит. Если Spotify не установлен, установщик скачает его с сервера самого Spotify.

Для YouTube Music и SoundCloud ничего дополнительно ставить не нужно: песню TuneStrip узнаёт у самой Windows.

## Что стоит знать

- В YouTube Music и SoundCloud ползунок меняет громкость всего браузера в Windows. Ползунок на сайте не двигается.
- Firefox сообщает Windows только об одном плеере, поэтому видео в соседней вкладке может скрыть музыку от полоски.
- SoundCloud проверен ещё не полностью.

## Конфиденциальность

В TuneStrip нет аккаунтов, рекламы и сбора данных. Настройки лежат в файле `.tunestrip.json` в папке пользователя. В интернет программа выходит, только чтобы скачать Spicetify и Spotify при установке и обложки Spotify.

## Можно ли менять код

Да, весь исходный код лежит здесь. Его можно изучать, улучшать и выкладывать свою версию.

- По лицензии MIT в каждой копии нужно сохранять указание автора и текст лицензии.
- Пожалуйста, напиши, что твоя версия основана на TuneStrip, дай ссылку на эту страницу и укажи, что изменил.
- Пожалуйста, не выдавай исходную идею и работу за свои.

Автор TuneStrip – **pipojups**.

TuneStrip – независимый проект. Он не связан со Spotify, YouTube, Google, SoundCloud и Spicetify и не одобрен ими.
