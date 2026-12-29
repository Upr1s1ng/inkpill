//! Tiny UI string table. Text is looked up by its English wording at the draw call
//! (`D2dRenderer::draw_text` / `measure_text`), so a missing entry simply stays English.

use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

pub static LANG: AtomicU8 = AtomicU8::new(0);

/// Codes shown in Settings, in `LANG` order.
pub const LANG_CODES: [&str; 8] = ["EN", "ES", "DE", "FR", "JA", "ZH", "SI", "TA"];

pub fn set_lang(l: u8) {
    LANG.store(l.min(7), Relaxed);
}

/// Translated text for the current language (English when no entry exists).
pub fn tr(s: &str) -> &str {
    let l = LANG.load(Relaxed) as usize;
    if l == 0 || l > 7 {
        return s;
    }
    lookup(s, l)
}

fn lookup(s: &str, l: usize) -> &str {
    for (en, t) in TABLE {
        if *en == s {
            let v = t[l - 1];
            return if v.is_empty() { s } else { v };
        }
    }
    s
}

/// (English, [es, de, fr, ja, zh, si, ta]); "" = keep English.
#[rustfmt::skip]
static TABLE: &[(&str, [&str; 7])] = &[
    ("Search, calculate, start a timer…", ["Busca, calcula, pon un temporizador…", "Suchen, rechnen, Timer starten…", "Chercher, calculer, lancer un minuteur…", "検索、計算、タイマー…", "搜索、计算、计时…", "", ""]),
    ("Enter searches the web", ["Intro busca en la web", "Enter sucht im Web", "Entrée cherche sur le Web", "Enter でウェブ検索", "回车搜索网页", "", ""]),
    ("Taken by another app", ["Usado por otra app", "Von anderer App belegt", "Pris par une autre app", "他のアプリが使用中", "已被其他应用占用", "", ""]),
    ("Press the new keys", ["Pulsa las teclas", "Tasten drücken", "Appuyez sur les touches", "新しいキーを押す", "请按新快捷键", "", ""]),
    ("Low battery", ["Batería baja", "Akku schwach", "Batterie faible", "バッテリー残量低下", "电量低", "", ""]),
    ("Bluetooth connected", ["Bluetooth conectado", "Bluetooth verbunden", "Bluetooth connecté", "Bluetooth 接続", "蓝牙已连接", "", ""]),
    ("Bluetooth disconnected", ["Bluetooth desconectado", "Bluetooth getrennt", "Bluetooth déconnecté", "Bluetooth 切断", "蓝牙已断开", "", ""]),
    ("Home", ["Inicio", "Start", "Accueil", "ホーム", "主页", "මුල් පිටුව", "முகப்பு"]),
    ("Music", ["Música", "Musik", "Musique", "音楽", "音乐", "සංගීතය", "இசை"]),
    ("Tasks", ["Tareas", "Aufgaben", "Tâches", "タスク", "任务", "කාර්යයන්", "பணிகள்"]),
    ("Focus", ["Enfoque", "Fokus", "Concentration", "集中", "专注", "අවධානය", "கவனம்"]),
    ("Water", ["Agua", "Wasser", "Eau", "水分", "喝水", "ජලය", "நீர்"]),
    ("Shelf", ["Estante", "Ablage", "Étagère", "棚", "暂存架", "රාක්කය", "அடுக்கு"]),
    ("Controls", ["Controles", "Steuerung", "Contrôles", "コントロール", "控制", "පාලන", "கட்டுப்பாடுகள்"]),
    ("Settings", ["Ajustes", "Einstellungen", "Paramètres", "設定", "设置", "සැකසුම්", "அமைப்புகள்"]),
    ("Good morning", ["Buenos días", "Guten Morgen", "Bonjour", "おはようございます", "早上好", "සුභ උදෑසනක්", "காலை வணக்கம்"]),
    ("Good afternoon", ["Buenas tardes", "Guten Tag", "Bon après-midi", "こんにちは", "下午好", "සුභ දහවලක්", "மதிய வணக்கம்"]),
    ("Good evening", ["Buenas tardes", "Guten Abend", "Bonsoir", "こんばんは", "晚上好", "සුභ සන්ධ්‍යාවක්", "மாலை வணக்கம்"]),
    ("Good night", ["Buenas noches", "Gute Nacht", "Bonne nuit", "おやすみなさい", "晚安", "සුභ රාත්‍රියක්", "இனிய இரவு"]),
    ("Nothing playing", ["Nada en reproducción", "Nichts wird abgespielt", "Aucune lecture", "再生中のものはありません", "没有正在播放的内容", "කිසිවක් වාදනය නොවේ", "எதுவும் இயங்கவில்லை"]),
    ("Pause", ["Pausa", "Pause", "Pause", "一時停止", "暂停", "විරාමය", "இடைநிறுத்து"]),
    ("Paused", ["En pausa", "Pausiert", "En pause", "一時停止中", "已暂停", "", ""]),
    ("Start", ["Iniciar", "Start", "Démarrer", "開始", "开始", "ආරම්භ", "தொடங்கு"]),
    ("Reset", ["Restablecer", "Zurücksetzen", "Réinitialiser", "リセット", "重置", "යළි පිහිටුවන්න", "மீட்டமை"]),
    ("Save", ["Guardar", "Speichern", "Enregistrer", "保存", "保存", "සුරකින්න", "சேமி"]),
    ("Clear", ["Borrar", "Leeren", "Effacer", "クリア", "清除", "", ""]),
    ("Open", ["Abrir", "Öffnen", "Ouvrir", "開く", "打开", "විවෘත කරන්න", "திற"]),
    ("Retry", ["Reintentar", "Erneut", "Réessayer", "再試行", "重试", "", ""]),
    ("Connect", ["Conectar", "Verbinden", "Connecter", "接続", "连接", "", ""]),
    ("Linked", ["Vinculado", "Verknüpft", "Lié", "連携済み", "已关联", "", ""]),
    ("Not linked", ["No vinculado", "Nicht verknüpft", "Non lié", "未連携", "未关联", "", ""]),
    ("Unlink", ["Desvincular", "Trennen", "Dissocier", "連携解除", "取消关联", "", ""]),
    ("Mute", ["Silenciar", "Stumm", "Muet", "ミュート", "静音", "නිශ්ශබ්ද", "ஒலியடக்கு"]),
    ("Unmute", ["Activar sonido", "Laut", "Réactiver", "ミュート解除", "取消静音", "", ""]),
    ("Deafen", ["Ensordecer", "Taub", "Sourdine", "スピーカーミュート", "耳聋", "", ""]),
    ("Leave", ["Salir", "Verlassen", "Quitter", "退出", "离开", "", ""]),
    ("Theme", ["Tema", "Design", "Thème", "テーマ", "主题", "", ""]),
    ("Dark", ["Oscuro", "Dunkel", "Sombre", "ダーク", "深色", "අඳුරු", "இருண்ட"]),
    ("Light", ["Claro", "Hell", "Clair", "ライト", "浅色", "ආලෝක", "ஒளி"]),
    ("Auto", ["Auto", "Auto", "Auto", "自動", "自动", "", ""]),
    ("Left", ["Izquierda", "Links", "Gauche", "左", "左", "", ""]),
    ("Right", ["Derecha", "Rechts", "Droite", "右", "右", "", ""]),
    ("Centre", ["Centro", "Mitte", "Centre", "中央", "居中", "", ""]),
    ("Small", ["Pequeño", "Klein", "Petit", "小", "小", "", ""]),
    ("Regular", ["Normal", "Normal", "Normal", "標準", "标准", "", ""]),
    ("Large", ["Grande", "Groß", "Grand", "大", "大", "", ""]),
    ("Compact", ["Compacto", "Kompakt", "Compact", "コンパクト", "紧凑", "", ""]),
    ("Off", ["No", "Aus", "Non", "オフ", "关", "අක්‍රිය", "அணை"]),
    ("Done", ["Hecho", "Fertig", "Terminé", "完了", "完成", "නිමයි", "முடிந்தது"]),
    ("Check now", ["Buscar ahora", "Jetzt prüfen", "Vérifier", "今すぐ確認", "立即检查", "", ""]),
    ("You're up to date", ["Estás al día", "Alles aktuell", "Vous êtes à jour", "最新の状態です", "已是最新版本", "", ""]),
    ("About", ["Acerca de", "Info", "À propos", "情報", "关于", "පිළිබඳව", "பற்றி"]),
    ("General", ["General", "Allgemein", "Général", "一般", "常规", "සාමාන්‍ය", "பொது"]),
    ("Alerts", ["Avisos", "Hinweise", "Alertes", "通知", "提醒", "", ""]),
    ("Appearance", ["Apariencia", "Darstellung", "Apparence", "外観", "外观", "", ""]),
    ("Integrations", ["Integraciones", "Integrationen", "Intégrations", "連携", "集成", "", ""]),
    ("Quiet hours", ["Horas de silencio", "Ruhezeiten", "Heures calmes", "サイレント時間", "免打扰时段", "", ""]),
    ("Reminders", ["Recordatorios", "Erinnerungen", "Rappels", "リマインダー", "提醒事项", "", ""]),
    ("Downloads", ["Descargas", "Downloads", "Téléchargements", "ダウンロード", "下载", "", ""]),
    ("Clipboard", ["Portapapeles", "Zwischenablage", "Presse-papiers", "クリップボード", "剪贴板", "", ""]),
    ("Files", ["Archivos", "Dateien", "Fichiers", "ファイル", "文件", "", ""]),
    ("Stopwatch", ["Cronómetro", "Stoppuhr", "Chronomètre", "ストップウォッチ", "秒表", "ස්ටොප්වොච්", "ஸ்டாப்வாட்ச்"]),
    ("Timer", ["Temporizador", "Timer", "Minuteur", "タイマー", "计时器", "", ""]),
    ("Upcoming", ["Próximo", "Demnächst", "À venir", "予定", "即将到来", "", ""]),
    ("Today", ["Hoy", "Heute", "Aujourd'hui", "今日", "今天", "අද", "இன்று"]),
    ("Ready", ["Listo", "Bereit", "Prêt", "準備完了", "就绪", "", ""]),
    ("Running", ["En curso", "Läuft", "En cours", "実行中", "运行中", "", ""]),
    ("Lap", ["Vuelta", "Runde", "Tour", "ラップ", "分段", "", ""]),
    ("Language", ["Idioma", "Sprache", "Langue", "言語", "语言", "භාෂාව", "மொழி"]),
    ("Style", ["Estilo", "Stil", "Style", "スタイル", "样式", "", ""]),
    ("Position", ["Posición", "Position", "Position", "位置", "位置", "", ""]),
    ("Quick launch", ["Inicio rápido", "Schnellstart", "Lancement rapide", "クイック起動", "快速启动", "", ""]),
    ("Open Settings", ["Abrir ajustes", "Einstellungen öffnen", "Ouvrir les paramètres", "設定を開く", "打开设置", "", ""]),
    ("Version, updates and credits", ["Versión, actualizaciones y créditos", "Version, Updates und Danksagung", "Version, mises à jour et crédits", "バージョン、更新、クレジット", "版本、更新与致谢", "", ""]),
    ("Interface language", ["Idioma de la interfaz", "Sprache der Oberfläche", "Langue de l'interface", "表示言語", "界面语言", "", ""]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_is_identity_and_unknown_falls_back() {
        for (en, _) in TABLE {
            assert!(!lookup(en, 1).is_empty());
        }
        assert_eq!(lookup("Zzz not a string", 3), "Zzz not a string");
    }

    #[test]
    fn translates_and_keeps_english_when_blank() {
        assert_eq!(lookup("Home", 2), "Start");
        assert_eq!(lookup("Clear", 6), "Clear"); // si blank -> English
        assert_eq!(lookup("Home", 7), "முகப்பு");
    }

    #[test]
    fn no_duplicate_keys() {
        let mut seen = std::collections::HashSet::new();
        for (en, _) in TABLE {
            assert!(seen.insert(*en), "duplicate {en}");
        }
    }
}
