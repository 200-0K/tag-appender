//! Text in any language: files in old encodings, and names that are written differently but look the same.

use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};
use encoding_rs::Encoding;
use std::borrow::Cow;
use std::sync::LazyLock;
use unicode_normalization::{is_nfc, UnicodeNormalization};

/// Reads text that does not say how it is written. That is UTF-8 today, but older programs write Japanese, Chinese,
/// Russian and other texts each in their own way. `whole` is false if the text goes on after these bytes.
pub fn decode(bytes: &[u8], whole: bool) -> String {
    if Encoding::for_bom(bytes).is_none() {
        match std::str::from_utf8(bytes) {
            // The way of Japanese e-mail only uses plain letters, and marks where they mean something else.
            Ok(text) if !text.contains("\u{1b}$") => return text.to_owned(),
            // The end was cut off within a character.
            Err(e) if !whole && e.error_len().is_none() => {
                return String::from_utf8_lossy(&bytes[..e.valid_up_to()]).into_owned()
            }
            _ => {}
        }
    }
    let mut detector = EncodingDetector::new(Iso2022JpDetection::Allow);
    detector.feed(bytes, whole);
    // A mark at the start of the text goes before what the detector says.
    detector.guess(None, Utf8Detection::Deny).decode(bytes).0.into_owned()
}

/// One way to write each character. A Mac writes `が` as two characters in file names, which would make a second tag
/// that looks the same.
pub fn unified(text: &str) -> Cow<'_, str> {
    if is_nfc(text) {
        text.into()
    } else {
        text.nfc().collect::<String>().into()
    }
}

/// What a search compares. `cafe` finds `Café`, `テスト` finds `ﾃｽﾄ`, and `istanbul` finds `İstanbul`.
/// The interface does the same with tags in `fold`.
pub fn folded(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    let mut folded = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        match FOLDED.get(c) {
            Some(letters) => folded.push_str(letters),
            None => folded.extend(fold(c)),
        }
    }
    folded
}

fn fold(c: char) -> impl Iterator<Item = char> {
    let letters = c.nfkd().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).flat_map(char::to_lowercase);
    // Greek has two forms of one letter, and Turkish two letters that share their capital with others.
    letters.map(|c| match c {
        'ς' => 'σ',
        'ı' => 'i',
        c => c,
    })
}

/// The folded form of every common character, prepared once. A search goes through all names of a folder, and
/// working it out each time takes 20 times as long.
static FOLDED: LazyLock<Table> = LazyLock::new(|| {
    let mut table = Table { text: String::new(), starts: vec![0] };
    for code in 0..=u32::from(u16::MAX) {
        // Half of a pair is no character.
        table.text.extend(char::from_u32(code).into_iter().flat_map(fold));
        table.starts.push(table.text.len() as u32);
    }
    table
});

struct Table {
    text: String,
    /// Where each character starts in the text. It ends where the next one starts.
    starts: Vec<u32>,
}

impl Table {
    fn get(&self, c: char) -> Option<&str> {
        let at = c as usize;
        let end = *self.starts.get(at + 1)?;
        Some(&self.text[self.starts[at] as usize..end as usize])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use encoding_rs::*;

    #[test]
    fn reads_subtitles_in_old_encodings() {
        for (encoding, lines) in [
            (SHIFT_JIS, ["お前はもう死んでいる。", "何だと？ そんなことはない！"]),
            (EUC_JP, ["お前はもう死んでいる。", "今日はいい天気ですね。"]),
            (ISO_2022_JP, ["お前はもう死んでいる。", "今日はいい天気ですね。"]),
            (GBK, ["你好，世界！", "今天天气很好。我们去公园吧。"]),
            (BIG5, ["你好，世界！", "今天天氣很好。我們去公園吧。"]),
            (EUC_KR, ["안녕하세요, 반갑습니다.", "오늘 날씨가 정말 좋네요."]),
            (WINDOWS_1251, ["Привет, как дела?", "Сегодня хорошая погода."]),
            (KOI8_U, ["Привет, как дела?", "Сегодня хорошая погода."]),
            (WINDOWS_1253, ["Καλημέρα, τι κάνεις;", "Σήμερα έχει καλό καιρό."]),
            (WINDOWS_1255, ["שלום, מה שלומך?", "היום מזג האוויר יפה."]),
            (WINDOWS_1256, ["مرحبا بك في المملكة", "كيف حالك اليوم؟"]),
            (WINDOWS_874, ["สวัสดีครับ คุณสบายดีไหม", "วันนี้อากาศดีมาก"]),
            (WINDOWS_1254, ["Günaydın, nasılsın?", "Bugün hava çok güzel, ışıklar yanıyor."]),
            (WINDOWS_1250, ["Dzień dobry, jak się masz?", "Zażółć gęślą jaźń."]),
            (WINDOWS_1252, ["Schöne Grüße für Größe", "Où êtes-vous allés cet été ?"]),
        ] {
            let text =
                format!("1\n00:00:01,000 --> 00:00:02,000\n{}\n\n2\n00:00:03,000 --> 00:00:04,000\n{}\n", lines[0], lines[1]);
            let (bytes, _, unknown) = encoding.encode(&text);
            assert!(!unknown, "{}", encoding.name());
            assert_eq!(decode(&bytes, true), text, "{}", encoding.name());
        }
    }

    #[test]
    fn reads_marked_and_cut_text() {
        let wide = |mark: [u8; 2], bytes: fn(u16) -> [u8; 2]| {
            mark.into_iter().chain("日本語".encode_utf16().flat_map(bytes)).collect::<Vec<u8>>()
        };
        assert_eq!(decode(&wide([0xff, 0xfe], u16::to_le_bytes), true), "日本語");
        assert_eq!(decode(&wide([0xfe, 0xff], u16::to_be_bytes), true), "日本語");
        assert_eq!(decode("\u{feff}日本語".as_bytes(), true), "日本語");
        assert_eq!(decode(&"日本語".as_bytes()[..8], false), "日本");
        assert_eq!(decode(b"", true), "");
    }

    #[test]
    fn finds_names_however_they_are_written() {
        for (name, search) in [
            ("Café.png", "cafe"),
            ("Cafe\u{301}.png", "Café"),
            ("ガギグ.png", "ｶﾞｷﾞ"),
            ("か\u{3099}き.png", "がき"),
            ("ﾃｽﾄ.png", "テスト"),
            ("第１０話.mkv", "第10話"),
            ("İstanbul.jpg", "istanbul"),
            ("Σίσυφος.txt", "σισυφοσ"),
            ("ПРИВЕТ.txt", "привет"),
            ("한국어.png", "한국"),
            ("IŞIK.png", "ışık"),
            ("𝐁old 😀.png", "bold 😀"),
        ] {
            assert!(folded(name).contains(&folded(search)), "{search} in {name}");
        }
        assert!(!folded("ハハ.png").contains(&folded("パパ")));
    }
}
