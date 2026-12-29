// Explanations shared by the GTK and Win32 controls.
pub struct Hints {
    pub source: &'static str,
    pub system: &'static str,
    pub mic: &'static str,
    pub tracks: &'static str,
    pub minutes: &'static str,
    pub codec: &'static str,
    pub fps: &'static str,
    pub bitrate: &'static str,
    pub record: &'static str,
    pub replay: &'static str,
    pub save: &'static str,
    pub auto: &'static str,
    pub language: &'static str,
    pub folder: &'static str,
    pub hover: &'static str,
}

impl Hints {
    pub fn new(english: bool) -> Self {
        if english {
            Self {
                source: "Record the whole desktop or one window. Keep the selected window open and visible.",
                system: "Records everything playing through the selected speakers or headphones, even when you capture just one window.",
                mic: "Choose the input for your voice. Select Off to record without a microphone.",
                tracks: "Mix combines all audio. Separate keeps each source on its own track for editing. Mix + tracks gives you both.",
                minutes: "How far back a replay can go. Longer clips need more buffer space. If you just enabled replay, only the time captured so far is saved.",
                codec: "H.264 works in most players. HEVC, VP9 and AV1 can keep more detail at the same bitrate but may need more processing power.",
                fps: "Frames recorded per second. 30 is good for desktop work. 60 makes fast motion smoother and uses more resources.",
                bitrate: "Video data per second. A higher value can preserve detail in motion but increases file size and replay buffer use.",
                record: "Start recording now. Press again to finish and save an MP4.",
                replay: "Keep the last few minutes in a rolling buffer. Turning this off discards unsaved footage and frees the buffer.",
                save: "Save the recent footage as a separate MP4 while replay keeps running. Enable replay before the moment you want to capture.",
                auto: "Selects H.264 and adjusts frame rate and bitrate for your computer. Replaces manual video settings.",
                language: "Switch the interface between English and Russian. Recording quality stays the same.",
                folder: "Open the folder containing saved recordings and replays.",
                hover: "Hover over a setting to see what it does.",
            }
        } else {
            Self {
                source: "Записывайте весь рабочий стол или одно окно. Оставьте выбранное окно открытым и видимым.",
                system: "Записывает всё, что звучит в выбранных колонках или наушниках, даже при захвате одного окна.",
                mic: "Выберите устройство для записи голоса. Чтобы записывать без микрофона, выберите «Выкл.».",
                tracks: "Микс объединяет звуки. Раздельные дорожки позволяют менять громкость каждого источника при монтаже. Можно сохранить и микс, и отдельные дорожки.",
                minutes: "Сколько последних минут можно сохранить. Чем дольше повтор, тем больше места нужно для буфера. Если повтор включён недавно, сохранится доступная часть.",
                codec: "H.264 подходит для большинства плееров. HEVC, VP9 и AV1 могут сохранить больше деталей при том же битрейте, но требуют больше ресурсов без аппаратного ускорения.",
                fps: "Число кадров в секунду. Для рабочего стола обычно хватает 30. При 60 движение в играх плавнее, но нагрузка выше.",
                bitrate: "Объём видеоданных за секунду. Чем выше значение, тем лучше видны детали в движении, но тем больше файл и буфер повтора.",
                record: "Начать запись с этого момента. Нажмите ещё раз, чтобы завершить запись и сохранить MP4.",
                replay: "Хранит последние минуты записи в буфере. При выключении несохранённые фрагменты удаляются, а память освобождается.",
                save: "Сохраняет последние минуты в отдельный MP4 и продолжает накапливать повтор. Включите повтор заранее.",
                auto: "Выбирает H.264, частоту кадров и битрейт с учётом возможностей компьютера. Заменяет ручные настройки видео.",
                language: "Переключает язык интерфейса между русским и английским. На качество записи не влияет.",
                folder: "Открывает папку с готовыми записями и повторами.",
                hover: "Наведите курсор на настройку для подсказки.",
            }
        }
    }
}
