mod hints;
use crate::{App, system};
use gtk::prelude::*;
use hints::Hints;

impl App {
    pub fn folder_hint(&self) {
        let path = &self.settings.borrow().folder;
        let hint = self.tr(
            "Выберите папку для новых записей и повторов. Сейчас выбрана",
            "Choose where to save new recordings and replays. Current folder",
        );
        self.ui
            .location
            .set_tooltip_text(Some(&format!("{hint}\n{}", path.display())));
    }

    pub fn explain_settings(&self) {
        let ui = &self.ui;
        let tips = Hints::new(self.settings.borrow().english);
        ui.hover.set_label(tips.hover);
        self.folder_hint();
        ui.folder.set_tooltip_text(Some(tips.folder));
        ui.lang.set_tooltip_text(Some(tips.language));
        let source = if system::wayland() {
            self.tr("При запуске записи или повтора выберите экран или окно в системном диалоге и разрешите захват.",
                    "When recording or replay starts, choose a screen or window in the system dialog and allow capture.")
        } else {
            tips.source
        };
        let apps = self.tr("Выберите программы, звук которых нужно записать. Сначала включите в них воспроизведение. Чтобы звук не дублировался, общий звук системы отключится.",
                           "Choose which apps to record. Start playback in each app first. System audio turns off to avoid recording the same sound twice.");
        let tracks = format!(
            "{}\n{}",
            tips.tracks,
            self.tr(
                "В режиме «Свой микшер» нажмите шестерёнку и назначьте источники вручную.",
                "For Custom mixer, click the gear to route sources manually."
            )
        );
        for (label, (widget, tip)) in ui.fields.iter().zip([
            (ui.screen.upcast_ref::<gtk::Widget>(), source),
            (ui.system.upcast_ref(), tips.system),
            (ui.mic.upcast_ref(), tips.mic),
            (ui.apps.upcast_ref(), apps),
            (ui.tracks.upcast_ref(), tracks.as_str()),
        ]) {
            label.set_tooltip_text(Some(tip));
            widget.set_tooltip_text(Some(tip));
        }

        ui.mic_settings.set_tooltip_text(Some(self.tr(
            "Настройте громкость голоса, задержку и фильтры микрофона.",
            "Adjust voice level, timing and microphone filters.",
        )));
        ui.track_settings.set_tooltip_text(Some(self.tr(
            "Настройте громкость источников и выберите, какие звуки попадут на каждую дорожку.",
            "Set source levels and choose which sounds go to each track.",
        )));
        ui.auto.set_tooltip_text(Some(&format!(
            "{}\n{}",
            tips.auto,
            self.tr(
                "Включает автоматический выбор кодировщика и подбирает режим предпросмотра.",
                "Also enables automatic encoder selection and adjusts preview quality."
            )
        )));
        ui.fps.set_tooltip_text(Some(tips.fps));
        ui.video_codec.set_tooltip_text(Some(tips.codec));
        ui.codec.set_tooltip_text(Some(self.tr(
            "«Авто» пробует кодировщик видеокарты и при необходимости использует процессор. Выберите «Только процессор», если аппаратная запись работает со сбоями.",
            "Auto tries the graphics card first and falls back to the CPU. Choose CPU only if hardware recording causes problems.")));
        ui.minutes.set_tooltip_text(Some(tips.minutes));
        ui.bitrate.set_tooltip_text(Some(tips.bitrate));
        ui.storage.set_tooltip_text(Some(self.tr(
            "ОЗУ хранит весь повтор в памяти.\n64 МиБ + диск оставляет в памяти последние 64 МиБ, а старые фрагменты переносит на диск.\nДиск сразу пишет во временные файлы. Они удаляются автоматически.",
            "RAM keeps the whole replay in memory.\n64 MiB + disk keeps the latest 64 MiB in memory and moves older footage to disk.\nDisk writes directly to temporary files that are cleaned up automatically.")));
        ui.hide_pointer.set_tooltip_text(Some(self.tr("Скрывает курсор в видео. На рабочем столе он останется видимым. В Wayland нужна поддержка системного диалога захвата.",
            "Hides the pointer in the video while keeping it visible on your desktop. On Wayland this requires portal support.")));
        ui.low_preview.set_tooltip_text(Some(self.tr("Предпросмотр обновляется реже, чтобы снизить нагрузку. Качество и частота кадров самой записи не меняются.",
            "Refreshes the preview less often to reduce load. Recording quality and frame rate stay the same.")));
        let keys = if system::wayland() {
            self.tr(
                "В Wayland сочетание работает, пока окно FastVideo активно.",
                "On Wayland, the FastVideo window must have focus.",
            )
        } else {
            self.tr(
                "Работает и в других окнах. «Выкл.» отключает только сочетание.",
                "Works in other windows too. Off disables only the shortcut.",
            )
        };
        let record = format!(
            "{}\n{keys}",
            self.tr(
                "Сочетание для начала и остановки обычной записи.",
                "Shortcut to start and stop a regular recording."
            )
        );
        let save = format!(
            "{}\n{keys}",
            self.tr(
                "Сочетание для сохранения повтора. Сначала включите повтор.",
                "Shortcut to save a replay. Enable replay first."
            )
        );
        ui.rec_key.set_tooltip_text(Some(&record));
        ui.save_key.set_tooltip_text(Some(&save));
        let appearance = self.tr(
            "Измените язык и светлую или тёмную тему FastVideo.",
            "Change the language and switch between light and dark themes.",
        );
        for (label, tip) in
            ui.prefs
                .iter()
                .zip([tips.bitrate, &record, &save, tips.minutes, appearance])
        {
            label.set_tooltip_text(Some(tip));
        }
        ui.replay.set_tooltip_text(Some(tips.replay));
        ui.replay_title.set_tooltip_text(Some(tips.replay));
        ui.replay_details.set_tooltip_text(Some(tips.minutes));
        ui.progress.set_tooltip_text(Some(self.tr(
            "Показывает, какая часть выбранной длительности уже доступна для сохранения.",
            "Shows how much of the selected replay length is available to save.",
        )));
        ui.save.set_tooltip_text(Some(tips.save));
        ui.record.set_tooltip_text(Some(tips.record));
    }
}
