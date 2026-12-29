# Third-party software

## FFmpeg

FastVideo runs [FFmpeg](https://ffmpeg.org/) as a separate program to capture and encode video and audio. The FastVideo 1.0.0 release packages do not bundle FFmpeg. Linux package managers can install it as a dependency. On Windows, supply `ffmpeg.exe` alongside FastVideo or on `PATH`.

FFmpeg is developed by the FFmpeg contributors. Most FFmpeg code is licensed under the GNU LGPL version 2.1 or later. Enabling optional GPL components makes the GPL apply to the resulting build. Run `ffmpeg -L` to see the license of your installed build and `ffmpeg -buildconf` to see its build configuration.

[FFmpeg licensing information](https://ffmpeg.org/legal.html) · [FFmpeg source code](https://ffmpeg.org/download.html#get-sources)

## Сведения на русском

FastVideo запускает [FFmpeg](https://ffmpeg.org/) как отдельную программу для захвата и кодирования видео и звука. Пакеты FastVideo 1.0.0 не содержат FFmpeg. В Linux пакетный менеджер может установить его как зависимость. В Windows поместите `ffmpeg.exe` рядом с FastVideo или добавьте папку с ним в `PATH`.

Большая часть кода FFmpeg распространяется по GNU LGPL версии 2.1 или более поздней. Если при сборке включены компоненты под GPL, эта лицензия применяется ко всей сборке FFmpeg. Команда `ffmpeg -L` покажет лицензию установленной сборки, а `ffmpeg -buildconf` — параметры сборки.

[Условия лицензирования FFmpeg](https://ffmpeg.org/legal.html) · [Исходный код FFmpeg](https://ffmpeg.org/download.html#get-sources)
