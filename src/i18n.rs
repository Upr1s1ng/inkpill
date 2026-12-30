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
    ("Asked by a script on this PC", ["Pregunta de un script de este PC", "Frage eines Skripts auf diesem PC", "Question d’un script de ce PC", "この PC のスクリプトからの質問", "来自本机脚本的提问", "", ""]),
    ("Pick a look", ["Elige un aspecto", "Aussehen wählen", "Choisissez une apparence", "見た目を選ぶ", "选择外观", "", ""]),
    ("The island at the top of your screen changes right away", ["La isla de arriba cambia al instante", "Die Insel oben ändert sich sofort", "L’île en haut de l’écran change aussitôt", "画面上のアイランドがすぐに変わります", "屏幕顶部的岛会立即变化", "", ""]),
    ("What it shows when closed", ["Qué muestra cerrada", "Was sie geschlossen zeigt", "Ce qu’elle montre fermée", "閉じたときの表示", "收起时显示什么", "", ""]),
    ("Click a place, then choose what it shows", ["Pulsa un lugar y elige su contenido", "Platz anklicken, dann Inhalt wählen", "Cliquez sur une place, puis choisissez", "場所をクリックして内容を選ぶ", "点击位置，再选内容", "", ""]),
    ("Extras", ["Extras", "Extras", "Extras", "追加機能", "附加功能", "", ""]),
    ("All of these can be changed later", ["Todo se puede cambiar después", "Alles lässt sich später ändern", "Tout peut être changé plus tard", "どれも後で変更できます", "以后都可以更改", "", ""]),
    ("The minimal line has no room for these. Edge and Pill show them", ["La línea mínima no tiene sitio para esto. Borde y Píldora sí", "Die Minimal-Linie hat dafür keinen Platz. Rand und Pille zeigen es", "La ligne minimale n’a pas la place. Bord et Pilule les montrent", "最小表示には入りません。端とピルで表示されます", "极简样式放不下这些，边缘和胶囊样式可以显示", "", ""]),
    ("Edge", ["Borde", "Rand", "Bord", "端", "边缘", "", ""]),
    ("Pill", ["Píldora", "Pille", "Pilule", "ピル", "胶囊", "", ""]),
    ("Minimal", ["Mínima", "Minimal", "Minimal", "最小", "极简", "", ""]),
    ("Part of the screen's edge", ["Parte del borde de la pantalla", "Teil des Bildschirmrands", "Fait partie du bord", "画面の端の一部", "与屏幕边缘相连", "", ""]),
    ("Floats just below the edge", ["Flota bajo el borde", "Schwebt unter dem Rand", "Flotte sous le bord", "端のすぐ下に浮く", "悬浮在边缘下方", "", ""]),
    ("A thin line until you need it", ["Una línea fina hasta usarla", "Eine Linie, bis man sie braucht", "Une ligne fine au repos", "使うまでは細い線", "平时只是一条细线", "", ""]),
    ("Auto follows Windows", ["Auto sigue a Windows", "Auto folgt Windows", "Auto suit Windows", "自動は Windows に合わせる", "自动跟随 Windows", "", ""]),
    ("Lyrics on the closed island", ["Letra en la isla cerrada", "Liedtext auf der geschlossenen Insel", "Paroles sur l’île fermée", "閉じた状態で歌詞を表示", "收起时显示歌词", "", ""]),
    ("Looks each song up on the internet by its title and artist", ["Busca cada canción en internet por título y artista", "Sucht jeden Song im Internet nach Titel und Künstler", "Cherche chaque chanson sur Internet par titre et artiste", "曲名とアーティスト名でネット検索します", "按歌名和歌手在网上查找", "", ""]),
    ("Discord, Spotify, a calendar and AI agents are linked in Settings > Integrations", ["Discord, Spotify, el calendario y los agentes de IA se vinculan en Ajustes > Integraciones", "Discord, Spotify, Kalender und KI-Agenten: Einstellungen > Integrationen", "Discord, Spotify, agenda et agents IA : Réglages > Intégrations", "Discord、Spotify、カレンダー、AI は「設定 > 連携」で接続", "Discord、Spotify、日历和 AI 代理在“设置 > 集成”中连接", "", ""]),
    ("Skip setup", ["Omitir", "Überspringen", "Passer", "スキップ", "跳过", "", ""]),
    ("Next", ["Siguiente", "Weiter", "Suivant", "次へ", "下一步", "", ""]),
    ("Run setup again", ["Repetir la configuración", "Einrichtung wiederholen", "Relancer la configuration", "設定をやり直す", "重新运行设置", "", ""]),
    ("Look, closed island and extras in three steps", ["Aspecto, isla cerrada y extras en tres pasos", "Aussehen, geschlossene Insel und Extras in drei Schritten", "Apparence, île fermée et extras en trois étapes", "見た目・閉じた状態・追加機能を 3 ステップで", "三步设置外观、收起显示和附加功能", "", ""]),
    ("All set", ["Listo", "Alles bereit", "Tout est prêt", "準備完了", "设置完成", "", ""]),
    ("Click the island to open it", ["Pulsa la isla para abrirla", "Insel anklicken, um sie zu öffnen", "Cliquez sur l’île pour l’ouvrir", "アイランドをクリックして開く", "点击岛即可打开", "", ""]),
    ("Rest the pointer on the island to open it", ["Deja el puntero sobre la isla para abrirla", "Zeiger auf die Insel halten, um sie zu öffnen", "Posez le pointeur sur l’île pour l’ouvrir", "ポインターを重ねると開きます", "把指针停在岛上即可打开", "", ""]),
    ("Quiet from", ["Silencio desde", "Ruhe ab", "Silence dès", "開始", "开始时间", "", ""]),
    ("Quiet until", ["Silencio hasta", "Ruhe bis", "Silence jusqu’à", "終了", "结束时间", "", ""]),
    ("When quiet hours begin", ["Cuándo empiezan las horas de silencio", "Wann die Ruhezeit beginnt", "Quand les heures calmes commencent", "サイレント時間の始まり", "免打扰何时开始", "", ""]),
    ("When alerts come back", ["Cuándo vuelven los avisos", "Wann Hinweise wiederkommen", "Quand les alertes reviennent", "通知が戻る時刻", "提醒何时恢复", "", ""]),
    ("Between the times below only volume, battery and media show", ["Entre estas horas solo se ven volumen, batería y música", "In dieser Zeit erscheinen nur Lautstärke, Akku und Medien", "Entre ces heures : volume, batterie et médias seulement", "下の時間帯は音量・電池・音楽のみ表示", "在下面的时段内只显示音量、电量和媒体", "", ""]),
    ("Quiet while you focus", ["Silencio al concentrarte", "Ruhe beim Fokussieren", "Silence pendant le focus", "集中中は静かに", "专注时免打扰", "", ""]),
    ("Messages wait until a focus round is over. Timers and tasks still show", ["Los mensajes esperan al final de la ronda. Temporizadores y tareas se ven", "Nachrichten warten bis zum Ende der Runde. Timer und Aufgaben erscheinen", "Les messages attendent la fin du cycle. Minuteurs et tâches s’affichent", "集中が終わるまで通知を保留。タイマーとタスクは表示", "专注结束前消息会等待，计时和任务照常显示", "", ""]),
    ("Nothing has a time yet. Try “Call Alex 15:30”", ["Nada tiene hora aún. Prueba “Call Alex 15:30”", "Noch nichts mit Uhrzeit. Versuche „Call Alex 15:30“", "Rien n’a d’heure. Essayez « Call Alex 15:30 »", "時刻つきのタスクはありません。例: Call Alex 15:30", "还没有带时间的任务。试试“Call Alex 15:30”", "", ""]),
    ("Ticked tasks wait here until you clear them", ["Lo marcado espera aquí hasta que lo borres", "Erledigtes wartet hier, bis du es löschst", "Les tâches cochées restent ici jusqu’au nettoyage", "完了したタスクは消すまでここに残ります", "完成的任务会留在这里直到清除", "", ""]),
    ("Drop files here, drag them out later", ["Suelta archivos aquí y sácalos luego", "Dateien hier ablegen, später herausziehen", "Déposez des fichiers, reprenez-les plus tard", "ファイルをここに置き、あとで取り出す", "把文件放这里，稍后再拖出", "", ""]),
    ("Copy something, then click it here to paste it", ["Copia algo y púlsalo aquí para pegarlo", "Etwas kopieren, dann hier zum Einfügen klicken", "Copiez, puis cliquez ici pour coller", "コピーして、ここをクリックで貼り付け", "复制内容后，在这里点击即可粘贴", "", ""]),
    ("Apps show up here while they play sound", ["Las apps aparecen aquí al sonar", "Apps erscheinen hier, solange sie Ton abspielen", "Les apps apparaissent ici quand elles jouent du son", "音を出しているアプリがここに出ます", "正在播放声音的应用会出现在这里", "", ""]),
    ("Search, calculate, start a timer…", ["Busca, calcula, pon un temporizador…", "Suchen, rechnen, Timer starten…", "Chercher, calculer, lancer un minuteur…", "検索、計算、タイマー…", "搜索、计算、计时…", "", ""]),
    ("Enter searches the web", ["Intro busca en la web", "Enter sucht im Web", "Entrée cherche sur le Web", "Enter でウェブ検索", "回车搜索网页", "", ""]),
    ("Taken by another app", ["Usado por otra app", "Von anderer App belegt", "Pris par une autre app", "他のアプリが使用中", "已被其他应用占用", "", ""]),
    ("Press the new keys", ["Pulsa las teclas", "Tasten drücken", "Appuyez sur les touches", "新しいキーを押す", "请按新快捷键", "", ""]),
    ("Low battery", ["Batería baja", "Akku schwach", "Batterie faible", "バッテリー残量低下", "电量低", "", ""]),
    ("Bluetooth connected", ["Bluetooth conectado", "Bluetooth verbunden", "Bluetooth connecté", "Bluetooth 接続", "蓝牙已连接", "", ""]),
    ("Bluetooth disconnected", ["Bluetooth desconectado", "Bluetooth getrennt", "Bluetooth déconnecté", "Bluetooth 切断", "蓝牙已断开", "", ""]),
    ("Closed island", ["Isla cerrada", "Geschlossene Insel", "Île fermée", "閉じた状態", "收起时的岛", "", ""]),
    ("What it shows at rest, and when it hides", ["Qué muestra en reposo y cuándo se oculta", "Was sie im Ruhezustand zeigt und wann sie verschwindet", "Ce qu’elle montre au repos et quand elle se cache", "待機中の表示と隠れる条件", "平时显示什么，何时隐藏", "", ""]),
    ("Music, timers and calls take its place while they run", ["La música, los temporizadores y las llamadas ocupan su lugar", "Musik, Timer und Anrufe nehmen ihren Platz ein", "Musique, minuteurs et appels prennent sa place", "音楽・タイマー・通話中はそちらを表示", "播放音乐、计时或通话时会换成它们", "", ""]),
    ("Slots", ["Espacios", "Plätze", "Emplacements", "表示枠", "位置", "", ""]),
    ("Pick a place, then what it shows", ["Elige un lugar y lo que muestra", "Platz wählen, dann den Inhalt", "Choisissez une place, puis son contenu", "場所を選び、内容を選ぶ", "先选位置，再选内容", "", ""]),
    ("Clock", ["Reloj", "Uhr", "Heure", "時計", "时钟", "", ""]),
    ("Date", ["Fecha", "Datum", "Date", "日付", "日期", "", ""]),
    ("Battery", ["Batería", "Akku", "Batterie", "バッテリー", "电池", "", ""]),
    ("Device battery", ["Batería de aparatos", "Geräteakku", "Batterie d’appareil", "機器の電池", "设备电量", "", ""]),
    ("Weather", ["Tiempo", "Wetter", "Météo", "天気", "天气", "", ""]),
    ("Next event", ["Próximo evento", "Nächster Termin", "Prochain événement", "次の予定", "下个日程", "", ""]),
    ("Next task", ["Próxima tarea", "Nächste Aufgabe", "Prochaine tâche", "次のタスク", "下个任务", "", ""]),
    ("Processor", ["Procesador", "Prozessor", "Processeur", "CPU", "处理器", "", ""]),
    ("Memory", ["Memoria", "Speicher", "Mémoire", "メモリ", "内存", "", ""]),
    ("Network", ["Red", "Netzwerk", "Réseau", "ネットワーク", "网络", "", ""]),
    ("Eyes", ["Ojos", "Augen", "Yeux", "目", "眼睛", "", ""]),
    ("Nothing", ["Nada", "Nichts", "Rien", "なし", "无", "", ""]),
    ("Ring beside the clock", ["Anillo junto al reloj", "Ring neben der Uhr", "Anneau près de l’heure", "時計横のリング", "时钟旁的圆环", "", ""]),
    ("Fills up during the day", ["Se llena durante el día", "Füllt sich im Lauf des Tages", "Se remplit au fil de la journée", "一日を通して満ちる", "随一天逐渐填满", "", ""]),
    ("Eyes doze off after", ["Los ojos se duermen tras", "Augen schlafen ein nach", "Les yeux s’endorment après", "目が眠るまで", "眼睛多久后打盹", "", ""]),
    ("Time without you near the island", ["Tiempo sin acercarte a la isla", "Zeit ohne Maus in der Nähe", "Temps sans approcher de l’île", "近づかない時間", "鼠标多久没靠近", "", ""]),
    ("AUTO-HIDE", ["OCULTAR", "AUSBLENDEN", "MASQUAGE", "自動で隠す", "自动隐藏", "", ""]),
    ("Slide out of view", ["Ocultarse", "Verschwinden", "Se cacher", "隠れる", "滑出屏幕", "", ""]),
    ("Point at the top edge to see it", ["Apunta al borde superior para verla", "Zum Anzeigen an den oberen Rand zeigen", "Pointez le bord supérieur pour la voir", "画面上端を指すと表示", "指向屏幕顶部即可显示", "", ""]),
    ("Never", ["Nunca", "Nie", "Jamais", "しない", "从不", "", ""]),
    ("Always", ["Siempre", "Immer", "Toujours", "常に", "始终", "", ""]),
    ("Maximised", ["Maximizada", "Maximiert", "Agrandie", "最大化時", "最大化时", "", ""]),
    ("Apps", ["Apps", "Apps", "Applis", "アプリ", "应用", "", ""]),
    ("Apps to hide from", ["Apps ante las que ocultarse", "Apps, vor denen sie verschwindet", "Applis devant lesquelles se cacher", "隠れる対象のアプリ", "遇到这些应用时隐藏", "", ""]),
    ("One program name per line, like code.exe", ["Un programa por línea, como code.exe", "Ein Programm pro Zeile, z. B. code.exe", "Un programme par ligne, comme code.exe", "1行に1つ（例: code.exe）", "每行一个程序名，如 code.exe", "", ""]),
    ("Edit list", ["Editar lista", "Liste bearbeiten", "Modifier", "リストを編集", "编辑列表", "", ""]),
    ("Leave a thin line", ["Dejar una línea fina", "Dünne Linie lassen", "Laisser une fine ligne", "細い線を残す", "留一条细线", "", ""]),
    ("Shows where the island went", ["Indica dónde está la isla", "Zeigt, wo die Insel ist", "Montre où est l’île", "隠れた場所を示す", "标出岛的位置", "", ""]),
    ("IN GAMES", ["EN JUEGOS", "IN SPIELEN", "EN JEU", "ゲーム中", "游戏中", "", ""]),
    ("Thin line over games", ["Línea fina sobre los juegos", "Dünne Zeile über Spielen", "Fine ligne sur les jeux", "ゲーム上の細い表示", "游戏上的细条", "", ""]),
    ("Time, battery and load over borderless games. Any overlay can cost a little speed", ["Hora, batería y carga sobre juegos sin bordes. Puede restar algo de velocidad", "Zeit, Akku und Last über randlosen Spielen. Kann etwas Tempo kosten", "Heure, batterie et charge sur les jeux sans bordure. Peut ralentir un peu", "枠なしゲーム上に時刻・電池・負荷を表示。少し重くなることがあります", "在无边框游戏上显示时间、电量和负载，可能略微影响速度", "", ""]),
    ("Not recognised as a game?", ["¿No se reconoce como juego?", "Nicht als Spiel erkannt?", "Jeu non reconnu ?", "ゲームと認識されない？", "没被识别为游戏？", "", ""]),
    ("Add its program name to the list", ["Añade su programa a la lista", "Programmnamen zur Liste hinzufügen", "Ajoutez son programme à la liste", "プログラム名をリストに追加", "把程序名加入列表", "", ""]),
    ("Movement", ["Movimiento", "Bewegung", "Mouvement", "動き", "动效", "", ""]),
    ("Calm glides into place without a bounce", ["Suave se desliza sin rebote", "Ruhig gleitet ohne Nachfedern", "Calme glisse sans rebond", "「穏やか」は弾まずに動く", "“平稳”没有回弹", "", ""]),
    ("Springy", ["Elástico", "Federnd", "Élastique", "弾む", "弹性", "", ""]),
    ("Quick", ["Rápido", "Schnell", "Rapide", "速い", "快速", "", ""]),
    ("Calm", ["Suave", "Ruhig", "Calme", "穏やか", "平稳", "", ""]),
    ("Pointer", ["Puntero", "Mauszeiger", "Pointeur", "ポインター", "跟随鼠标", "", ""]),
    ("Numbered from the left. Pointer: the one you use", ["Numeradas desde la izquierda. Puntero: la que usas", "Von links nummeriert. Mauszeiger: der gerade benutzte", "Numérotés depuis la gauche. Pointeur : celui utilisé", "左から番号順。ポインター: 使用中の画面", "从左编号。跟随鼠标：正在使用的屏幕", "", ""]),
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
    ("Notifications", ["Notificaciones", "Benachrichtigungen", "Notifications", "通知", "通知", "", ""]),
    ("Clear all", ["Borrar todo", "Alle löschen", "Tout effacer", "すべて消去", "全部清除", "", ""]),
    ("Copy code", ["Copiar código", "Code kopieren", "Copier le code", "コードをコピー", "复制验证码", "", ""]),
    ("Copied", ["Copiado", "Kopiert", "Copié", "コピー済み", "已复制", "", ""]),
    ("Code copied", ["Código copiado", "Code kopiert", "Code copié", "コードをコピーしました", "验证码已复制", "", ""]),
    ("Kept out of the clipboard history", ["No queda en el historial del portapapeles", "Nicht im Verlauf der Zwischenablage", "Absent de l'historique du presse-papiers", "クリップボード履歴には残りません", "不会留在剪贴板历史中", "", ""]),
    ("Nothing here", ["Nada por aquí", "Nichts hier", "Rien ici", "何もありません", "这里没有内容", "", ""]),
    ("New ones stay on this list until Inkpill closes", ["Las nuevas quedan aquí hasta que se cierre Inkpill", "Neue bleiben hier, bis Inkpill beendet wird", "Les nouvelles restent ici jusqu'à la fermeture d'Inkpill", "新しい通知はInkpillを終了するまで残ります", "新通知会保留到 Inkpill 关闭为止", "", ""]),
    ("Microphone", ["Micrófono", "Mikrofon", "Micro", "マイク", "麦克风", "", ""]),
    ("Output", ["Salida", "Ausgabe", "Sortie", "出力", "输出", "", ""]),
    ("Mic on", ["Micro activo", "Mikro an", "Micro actif", "マイクオン", "麦克风开", "", ""]),
    ("Mic muted", ["Micro mudo", "Mikro stumm", "Micro coupé", "ミュート中", "已静音", "", ""]),
    ("Microphone on", ["Micrófono activado", "Mikrofon an", "Micro activé", "マイクオン", "麦克风已开启", "", ""]),
    ("Microphone muted", ["Micrófono silenciado", "Mikrofon stumm", "Micro coupé", "マイクをミュートしました", "麦克风已静音", "", ""]),
    ("Dark mode", ["Modo oscuro", "Dunkel", "Mode sombre", "ダークモード", "深色模式", "", ""]),
    ("Keep awake", ["Sin reposo", "Wach halten", "Rester actif", "スリープ防止", "保持唤醒", "", ""]),
    ("Kept awake", ["Sin reposo", "Bleibt wach", "Reste actif", "スリープ防止中", "保持唤醒中", "", ""]),
    ("Keep the PC awake", ["Mantener el PC activo", "Den PC wach halten", "Garder le PC actif", "PCをスリープさせない", "让电脑保持唤醒", "", ""]),
    ("The screen stays on too. A cup on the island shows it", ["La pantalla también sigue encendida. Una taza en la isla lo indica", "Der Bildschirm bleibt auch an. Eine Tasse auf der Insel zeigt es", "L'écran reste allumé aussi. Une tasse sur l'île l'indique", "画面もオンのままです。アイランドのカップが目印です", "屏幕也会保持开启，岛上的杯子会提示", "", ""]),
    ("No end", ["Sin fin", "Ohne Ende", "Sans fin", "無期限", "不限时", "", ""]),
    ("No longer kept awake", ["El reposo vuelve a estar activo", "Nicht mehr wach gehalten", "Le PC n'est plus maintenu actif", "スリープ防止を終了しました", "已停止保持唤醒", "", ""]),
    ("The PC may go to sleep again", ["El PC puede volver a suspenderse", "Der PC darf wieder schlafen", "Le PC peut se remettre en veille", "PCは再びスリープできます", "电脑可以再次进入睡眠", "", ""]),
    ("Windows' own pop-ups", ["Los avisos de Windows", "Einblendungen von Windows", "Les bannières de Windows", "Windowsのバナー", "Windows 自带横幅", "", ""]),
    ("AI AGENTS", ["AGENTES DE IA", "KI-AGENTEN", "AGENTS IA", "AIエージェント", "AI 代理", "", ""]),
    ("AI limit", ["Límite de IA", "KI-Limit", "Limite IA", "AIの上限", "AI 限额", "", ""]),
    ("Allow", ["Permitir", "Erlauben", "Autoriser", "許可", "允许", "", ""]),
    ("Deny", ["Denegar", "Ablehnen", "Refuser", "拒否", "拒绝", "", ""]),
    ("needs you", ["te necesita", "braucht dich", "a besoin de vous", "確認待ち", "需要你", "", ""]),
    ("need you", ["te necesitan", "brauchen dich", "ont besoin de vous", "確認待ち", "需要你", "", ""]),
    ("limit reached", ["límite alcanzado", "Limit erreicht", "limite atteinte", "上限に到達", "已达限额", "", ""]),
    ("done", ["listo", "fertig", "terminé", "完了", "完成", "", ""]),
    ("Connected", ["Conectado", "Verbunden", "Connecté", "接続済み", "已连接", "", ""]),
    ("Not connected", ["No conectado", "Nicht verbunden", "Non connecté", "未接続", "未连接", "", ""]),
    ("Not found on this PC", ["No está en este PC", "Auf diesem PC nicht gefunden", "Introuvable sur ce PC", "このPCにありません", "此电脑上未找到", "", ""]),
    ("Needs a repair", ["Necesita reparación", "Muss repariert werden", "À réparer", "修復が必要", "需要修复", "", ""]),
    ("Disconnect", ["Desconectar", "Trennen", "Déconnecter", "切断", "断开", "", ""]),
    ("Repair", ["Reparar", "Reparieren", "Réparer", "修復", "修复", "", ""]),
    ("Remove", ["Quitar", "Entfernen", "Retirer", "削除", "移除", "", ""]),
    ("Cancel", ["Cancelar", "Abbrechen", "Annuler", "キャンセル", "取消", "", ""]),
    ("Add it", ["Añadir", "Hinzufügen", "Ajouter", "追加", "添加", "", ""]),
    ("Time to answer", ["Tiempo para responder", "Zeit zum Antworten", "Temps de réponse", "回答時間", "回答时间", "", ""]),
    ("Then the agent asks in its own window", ["Después pregunta en su ventana", "Dann fragt er in seinem Fenster", "Ensuite, il demande dans sa fenêtre", "その後は自分の画面で確認します", "之后代理在自己的窗口询问", "", ""]),
    ("Claude Code limits", ["Límites de Claude Code", "Limits von Claude Code", "Limites de Claude Code", "Claude Codeの上限", "Claude Code 限额", "", ""]),
    ("App", ["App", "App", "App", "アプリ", "应用", "", ""]),
    ("Window", ["Ventana", "Fenster", "Fenêtre", "ウィンドウ", "窗口", "", ""]),
    ("File", ["Archivo", "Datei", "Fichier", "ファイル", "文件", "", ""]),
    ("Folder", ["Carpeta", "Ordner", "Dossier", "フォルダー", "文件夹", "", ""]),
    ("Setting", ["Ajuste", "Einstellung", "Réglage", "設定", "设置", "", ""]),
    ("Command", ["Comando", "Befehl", "Commande", "コマンド", "命令", "", ""]),
    ("Web search", ["Buscar en la web", "Websuche", "Recherche Web", "ウェブ検索", "网页搜索", "", ""]),
    ("Calendar", ["Calendario", "Kalender", "Calendrier", "カレンダー", "日历", "", ""]),
    ("Join", ["Unirse", "Beitreten", "Rejoindre", "参加", "加入", "", ""]),
    ("All day", ["Todo el día", "Ganztägig", "Toute la journée", "終日", "全天", "", ""]),
    ("Tomorrow", ["Mañana", "Morgen", "Demain", "明日", "明天", "", ""]),
    ("Nothing more today", ["Nada más hoy", "Heute nichts mehr", "Plus rien aujourd'hui", "今日はもう予定なし", "今天没有更多日程", "", ""]),
    ("Today's events, right here", ["Los eventos de hoy, aquí", "Die Termine von heute, hier", "Les événements du jour, ici", "今日の予定をここに", "今天的日程就在这里", "", ""]),
    ("Today's events on Home, a countdown before meetings and a Join button on the alert.", ["Eventos de hoy en Inicio, cuenta atrás y botón Unirse en el aviso.", "Heutige Termine auf Start, ein Countdown und ein Beitreten-Knopf.", "Les événements du jour, un compte à rebours et un bouton Rejoindre.", "今日の予定、会議前のカウントダウン、通知の参加ボタン。", "主页显示今天的日程，会前倒计时，提醒上有加入按钮。", "", ""]),
    ("Copy your calendar's private iCal link, then press Paste link. It is stored encrypted on this PC.", ["Copia el enlace iCal privado y pulsa Pegar enlace. Se guarda cifrado en este PC.", "Privaten iCal-Link kopieren, dann Link einfügen. Er wird verschlüsselt gespeichert.", "Copiez le lien iCal privé, puis Coller le lien. Il est chiffré sur ce PC.", "非公開のiCalリンクをコピーして「リンクを貼り付け」。暗号化して保存します。", "复制日历的私密 iCal 链接，然后点“粘贴链接”。它会加密保存在本机。", "", ""]),
    ("Read again every 15 minutes, straight from your calendar's own server.", ["Se lee cada 15 minutos, directamente de su servidor.", "Alle 15 Minuten neu gelesen, direkt vom Kalenderserver.", "Relu toutes les 15 minutes, directement depuis son serveur.", "15分ごとにカレンダーのサーバーから直接読み込みます。", "每 15 分钟直接从日历服务器读取。", "", ""]),
    ("Paste link", ["Pegar enlace", "Link einfügen", "Coller le lien", "リンクを貼り付け", "粘贴链接", "", ""]),
    ("Read now", ["Leer ahora", "Jetzt lesen", "Lire", "今すぐ読む", "立即读取", "", ""]),
    ("Reading…", ["Leyendo…", "Wird gelesen…", "Lecture…", "読み込み中…", "读取中…", "", ""]),
    ("CLIPBOARD HISTORY", ["HISTORIAL DEL PORTAPAPELES", "ZWISCHENABLAGE", "HISTORIQUE DU PRESSE-PAPIERS", "クリップボード履歴", "剪贴板历史", "", ""]),
    ("Never record from", ["Nunca guardar de", "Nie aufzeichnen aus", "Ne jamais enregistrer depuis", "記録しないアプリ", "从不记录", "", ""]),
    ("Password managers are always left out. Add your own programs", ["Los gestores de contraseñas nunca se guardan. Añade otros", "Passwortmanager nie. Eigene Programme ergänzen", "Jamais les gestionnaires de mots de passe. Ajoutez les vôtres", "パスワード管理アプリは常に対象外。他も追加できます", "密码管理器始终排除，可添加其他程序", "", ""]),
    ("Nothing copied matches", ["Nada copiado coincide", "Nichts Kopiertes passt", "Aucune copie ne correspond", "一致するコピーはありません", "没有匹配的内容", "", ""]),
    ("Search", ["Buscar", "Suchen", "Chercher", "検索", "搜索", "", ""]),
    ("Zip", ["Comprimir", "Zippen", "Zip", "Zip圧縮", "压缩", "", ""]),
    ("Zip all", ["Comprimir todo", "Alles zippen", "Tout zipper", "すべて圧縮", "全部压缩", "", ""]),
    ("Copy path", ["Copiar ruta", "Pfad kopieren", "Copier le chemin", "パスをコピー", "复制路径", "", ""]),
    ("Copy its text", ["Copiar su texto", "Text kopieren", "Copier le texte", "文字をコピー", "复制图中文字", "", ""]),
    ("Share", ["Compartir", "Teilen", "Partager", "共有", "共享", "", ""]),
    ("Recycle Bin", ["Papelera", "Papierkorb", "Corbeille", "ごみ箱", "回收站", "", ""]),
    ("Half size", ["Mitad de tamaño", "Halbe Größe", "Moitié", "半分のサイズ", "一半大小", "", ""]),
    ("Save as JPG", ["Guardar como JPG", "Als JPG", "En JPG", "JPGで保存", "存为 JPG", "", ""]),
    ("Save as PNG", ["Guardar como PNG", "Als PNG", "En PNG", "PNGで保存", "存为 PNG", "", ""]),
    ("Working…", ["Trabajando…", "Läuft…", "En cours…", "処理中…", "处理中…", "", ""]),
    ("Saved beside the original", ["Guardado junto al original", "Neben dem Original gespeichert", "Enregistré à côté de l'original", "元のファイルの隣に保存しました", "已保存在原文件旁", "", ""]),
    ("Moved to the Recycle Bin", ["Movido a la papelera", "In den Papierkorb verschoben", "Mis à la corbeille", "ごみ箱に移動しました", "已移到回收站", "", ""]),
    ("Zip, convert, share…", ["Comprimir, convertir, compartir…", "Zippen, umwandeln, teilen…", "Zipper, convertir, partager…", "圧縮、変換、共有…", "压缩、转换、共享…", "", ""]),
    ("Show in folder", ["Mostrar en la carpeta", "Im Ordner zeigen", "Afficher dans le dossier", "フォルダーで表示", "在文件夹中显示", "", ""]),
    ("Back", ["Atrás", "Zurück", "Retour", "戻る", "返回", "", ""]),
    ("To phone", ["Al móvil", "Aufs Handy", "Au téléphone", "スマホへ", "发到手机", "", ""]),
    ("Send to phone", ["Enviar al móvil", "Ans Handy senden", "Envoyer au téléphone", "スマホに送る", "发送到手机", "", ""]),
    ("The shelf can put files on a page on your own Wi-Fi for 10 minutes, unencrypted", ["Pone archivos en una página de tu Wi-Fi durante 10 minutos, sin cifrar", "Legt Dateien 10 Minuten auf eine Seite im eigenen WLAN, unverschlüsselt", "Met des fichiers sur une page de votre Wi-Fi pendant 10 minutes, sans chiffrement", "自宅のWi-Fi上のページに10分間ファイルを置きます（暗号化なし）", "把文件放到自家 Wi-Fi 的网页上 10 分钟，不加密", "", ""]),
    ("Scan with your phone", ["Escanea con el móvil", "Mit dem Handy scannen", "Scannez avec le téléphone", "スマホで読み取る", "用手机扫描", "", ""]),
    ("Stop", ["Parar", "Stopp", "Arrêter", "停止", "停止", "", ""]),
    ("Sent", ["Enviado", "Gesendet", "Envoyé", "送信済み", "已发送", "", ""]),
    ("Open on your phone", ["Abierto en el móvil", "Auf dem Handy offen", "Ouvert sur le téléphone", "スマホで開いています", "已在手机上打开", "", ""]),
    ("Same Wi-Fi only. The first phone to open it gets it", ["Solo en la misma Wi-Fi. Vale el primer móvil que la abra", "Nur im selben WLAN. Das erste Handy bekommt es", "Même Wi-Fi. Le premier téléphone qui l'ouvre la reçoit", "同じWi-Fiのみ。最初に開いたスマホだけが使えます", "仅限同一 Wi-Fi，第一部打开的手机有效", "", ""]),
    ("Ends in", ["Termina en", "Endet in", "Fin dans", "終了まで", "剩余", "", ""]),
    ("Shared with your phone", ["Compartido con tu móvil", "Mit dem Handy geteilt", "Partagé avec le téléphone", "スマホと共有中", "已与手机共享", "", ""]),
    ("Windows calls this network public.\nAt home? Set it to private in Windows", ["Windows considera pública esta red.\n¿En casa? Ponla como privada en Windows", "Windows stuft dieses Netz als öffentlich ein.\nZu Hause? In Windows auf privat stellen", "Windows considère ce réseau comme public.\nChez vous ? Passez-le en privé dans Windows", "このネットワークは「パブリック」です。\n自宅ならWindowsで「プライベート」に変更を", "Windows 将此网络视为公用。\n在家？请在 Windows 中设为专用", "", ""]),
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
