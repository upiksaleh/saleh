use saleh_reader::SurahId;

use Revelation::{Meccan, Medinan};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Revelation {
    Meccan,
    Medinan,
}

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the library currently displays the Latin name")
)]
pub(super) struct SurahMetadata {
    pub name: &'static str,
    pub arabic_name: &'static str,
    pub meaning_en: &'static str,
    pub meaning_id: &'static str,
    pub revelation: Revelation,
}

impl SurahMetadata {
    const fn new(
        name: &'static str,
        arabic_name: &'static str,
        meaning_en: &'static str,
        meaning_id: &'static str,
        revelation: Revelation,
    ) -> Self {
        Self {
            name,
            arabic_name,
            meaning_en,
            meaning_id,
            revelation,
        }
    }
}

pub(super) fn name(surah: SurahId) -> &'static str {
    metadata(surah).name
}

pub(super) fn metadata(surah: SurahId) -> &'static SurahMetadata {
    &METADATA[usize::from(surah.number() - 1)]
}

// Arabic names, English meanings, and revelation classifications come from Tanzil Quran Metadata
// v1.0, copyright (C) 2008-2009 Tanzil.info, licensed under CC BY 3.0.
// Source: https://tanzil.net/res/text/metadata/quran-data.xml
// License: https://creativecommons.org/licenses/by/3.0/
// Indonesian meanings are adapted for Saleh. Latin names retain Saleh's existing spelling.
// Entries follow surah number, starting at 1.
#[rustfmt::skip]
static METADATA: [SurahMetadata; 114] = [
    SurahMetadata::new("Al-Fatihah", "الفاتحة", "The Opening", "Pembukaan", Meccan),
    SurahMetadata::new("Al-Baqarah", "البقرة", "The Cow", "Sapi Betina", Medinan),
    SurahMetadata::new("Ali 'Imran", "آل عمران", "The Family of Imraan", "Keluarga Imran", Medinan),
    SurahMetadata::new("An-Nisa", "النساء", "The Women", "Perempuan", Medinan),
    SurahMetadata::new("Al-Ma'idah", "المائدة", "The Table", "Hidangan", Medinan),
    SurahMetadata::new("Al-An'am", "الأنعام", "The Cattle", "Binatang Ternak", Meccan),
    SurahMetadata::new("Al-A'raf", "الأعراف", "The Heights", "Tempat yang Tinggi", Meccan),
    SurahMetadata::new("Al-Anfal", "الأنفال", "The Spoils of War", "Rampasan Perang", Medinan),
    SurahMetadata::new("At-Tawbah", "التوبة", "The Repentance", "Tobat", Medinan),
    SurahMetadata::new("Yunus", "يونس", "Jonas", "Yunus", Meccan),
    SurahMetadata::new("Hud", "هود", "Hud", "Hud", Meccan),
    SurahMetadata::new("Yusuf", "يوسف", "Joseph", "Yusuf", Meccan),
    SurahMetadata::new("Ar-Ra'd", "الرعد", "The Thunder", "Guruh", Medinan),
    SurahMetadata::new("Ibrahim", "ابراهيم", "Abraham", "Ibrahim", Meccan),
    SurahMetadata::new("Al-Hijr", "الحجر", "The Rock", "Daerah Berbatu", Meccan),
    SurahMetadata::new("An-Nahl", "النحل", "The Bee", "Lebah", Meccan),
    SurahMetadata::new("Al-Isra", "الإسراء", "The Night Journey", "Perjalanan Malam", Meccan),
    SurahMetadata::new("Al-Kahf", "الكهف", "The Cave", "Gua", Meccan),
    SurahMetadata::new("Maryam", "مريم", "Mary", "Maryam", Meccan),
    SurahMetadata::new("Ta-Ha", "طه", "Taa-Haa", "Ta-Ha", Meccan),
    SurahMetadata::new("Al-Anbiya", "الأنبياء", "The Prophets", "Para Nabi", Meccan),
    SurahMetadata::new("Al-Hajj", "الحج", "The Pilgrimage", "Haji", Medinan),
    SurahMetadata::new("Al-Mu'minun", "المؤمنون", "The Believers", "Orang-Orang Beriman", Meccan),
    SurahMetadata::new("An-Nur", "النور", "The Light", "Cahaya", Medinan),
    SurahMetadata::new("Al-Furqan", "الفرقان", "The Criterion", "Pembeda", Meccan),
    SurahMetadata::new("Ash-Shu'ara", "الشعراء", "The Poets", "Para Penyair", Meccan),
    SurahMetadata::new("An-Naml", "النمل", "The Ant", "Semut", Meccan),
    SurahMetadata::new("Al-Qasas", "القصص", "The Stories", "Kisah-Kisah", Meccan),
    SurahMetadata::new("Al-'Ankabut", "العنكبوت", "The Spider", "Laba-Laba", Meccan),
    SurahMetadata::new("Ar-Rum", "الروم", "The Romans", "Bangsa Romawi", Meccan),
    SurahMetadata::new("Luqman", "لقمان", "Luqman", "Luqman", Meccan),
    SurahMetadata::new("As-Sajdah", "السجدة", "The Prostration", "Sujud", Meccan),
    SurahMetadata::new("Al-Ahzab", "الأحزاب", "The Clans", "Golongan yang Bersekutu", Medinan),
    SurahMetadata::new("Saba", "سبإ", "Sheba", "Saba", Meccan),
    SurahMetadata::new("Fatir", "فاطر", "The Originator", "Maha Pencipta", Meccan),
    SurahMetadata::new("Ya-Sin", "يس", "Yaseen", "Ya-Sin", Meccan),
    SurahMetadata::new("As-Saffat", "الصافات", "Those drawn up in Ranks", "Barisan-Barisan", Meccan),
    SurahMetadata::new("Sad", "ص", "The letter Saad", "Huruf Sad", Meccan),
    SurahMetadata::new("Az-Zumar", "الزمر", "The Groups", "Rombongan", Meccan),
    SurahMetadata::new("Ghafir", "غافر", "The Forgiver", "Maha Pengampun", Meccan),
    SurahMetadata::new("Fussilat", "فصلت", "Explained in detail", "Yang Dijelaskan secara Terperinci", Meccan),
    SurahMetadata::new("Ash-Shura", "الشورى", "Consultation", "Musyawarah", Meccan),
    SurahMetadata::new("Az-Zukhruf", "الزخرف", "Ornaments of gold", "Perhiasan Emas", Meccan),
    SurahMetadata::new("Ad-Dukhan", "الدخان", "The Smoke", "Asap", Meccan),
    SurahMetadata::new("Al-Jathiyah", "الجاثية", "Crouching", "Yang Berlutut", Meccan),
    SurahMetadata::new("Al-Ahqaf", "الأحقاف", "The Dunes", "Bukit-Bukit Pasir", Meccan),
    SurahMetadata::new("Muhammad", "محمد", "Muhammad", "Muhammad", Medinan),
    SurahMetadata::new("Al-Fath", "الفتح", "The Victory", "Kemenangan", Medinan),
    SurahMetadata::new("Al-Hujurat", "الحجرات", "The Inner Apartments", "Kamar-Kamar", Medinan),
    SurahMetadata::new("Qaf", "ق", "The letter Qaaf", "Huruf Qaf", Meccan),
    SurahMetadata::new("Adh-Dhariyat", "الذاريات", "The Winnowing Winds", "Angin yang Menerbangkan", Meccan),
    SurahMetadata::new("At-Tur", "الطور", "The Mount", "Gunung", Meccan),
    SurahMetadata::new("An-Najm", "النجم", "The Star", "Bintang", Meccan),
    SurahMetadata::new("Al-Qamar", "القمر", "The Moon", "Bulan", Meccan),
    SurahMetadata::new("Ar-Rahman", "الرحمن", "The Beneficent", "Maha Pengasih", Medinan),
    SurahMetadata::new("Al-Waqi'ah", "الواقعة", "The Inevitable", "Peristiwa yang Pasti Terjadi", Meccan),
    SurahMetadata::new("Al-Hadid", "الحديد", "The Iron", "Besi", Medinan),
    SurahMetadata::new("Al-Mujadilah", "المجادلة", "The Pleading Woman", "Perempuan yang Menggugat", Medinan),
    SurahMetadata::new("Al-Hashr", "الحشر", "The Exile", "Pengusiran", Medinan),
    SurahMetadata::new("Al-Mumtahanah", "الممتحنة", "She that is to be examined", "Perempuan yang Diuji", Medinan),
    SurahMetadata::new("As-Saff", "الصف", "The Ranks", "Barisan", Medinan),
    SurahMetadata::new("Al-Jumu'ah", "الجمعة", "Friday", "Jumat", Medinan),
    SurahMetadata::new("Al-Munafiqun", "المنافقون", "The Hypocrites", "Orang-Orang Munafik", Medinan),
    SurahMetadata::new("At-Taghabun", "التغابن", "Mutual Disillusion", "Terungkapnya Kerugian", Medinan),
    SurahMetadata::new("At-Talaq", "الطلاق", "Divorce", "Talak", Medinan),
    SurahMetadata::new("At-Tahrim", "التحريم", "The Prohibition", "Larangan", Medinan),
    SurahMetadata::new("Al-Mulk", "الملك", "The Sovereignty", "Kekuasaan", Meccan),
    SurahMetadata::new("Al-Qalam", "القلم", "The Pen", "Pena", Meccan),
    SurahMetadata::new("Al-Haqqah", "الحاقة", "The Reality", "Kenyataan yang Pasti", Meccan),
    SurahMetadata::new("Al-Ma'arij", "المعارج", "The Ascending Stairways", "Tempat-Tempat Naik", Meccan),
    SurahMetadata::new("Nuh", "نوح", "Noah", "Nuh", Meccan),
    SurahMetadata::new("Al-Jinn", "الجن", "The Jinn", "Jin", Meccan),
    SurahMetadata::new("Al-Muzzammil", "المزمل", "The Enshrouded One", "Orang yang Berselimut", Meccan),
    SurahMetadata::new("Al-Muddaththir", "المدثر", "The Cloaked One", "Orang yang Berkemul", Meccan),
    SurahMetadata::new("Al-Qiyamah", "القيامة", "The Resurrection", "Kebangkitan", Meccan),
    SurahMetadata::new("Al-Insan", "الانسان", "Man", "Manusia", Medinan),
    SurahMetadata::new("Al-Mursalat", "المرسلات", "The Emissaries", "Para Utusan", Meccan),
    SurahMetadata::new("An-Naba", "النبإ", "The Announcement", "Berita Besar", Meccan),
    SurahMetadata::new("An-Nazi'at", "النازعات", "Those who drag forth", "Yang Mencabut", Meccan),
    SurahMetadata::new("'Abasa", "عبس", "He frowned", "Dia Bermuka Masam", Meccan),
    SurahMetadata::new("At-Takwir", "التكوير", "The Overthrowing", "Penggulungan", Meccan),
    SurahMetadata::new("Al-Infitar", "الإنفطار", "The Cleaving", "Terbelah", Meccan),
    SurahMetadata::new("Al-Mutaffifin", "المطففين", "Defrauding", "Kecurangan Takaran", Meccan),
    SurahMetadata::new("Al-Inshiqaq", "الإنشقاق", "The Splitting Open", "Terbelah", Meccan),
    SurahMetadata::new("Al-Buruj", "البروج", "The Constellations", "Gugusan Bintang", Meccan),
    SurahMetadata::new("At-Tariq", "الطارق", "The Morning Star", "Bintang yang Datang pada Malam Hari", Meccan),
    SurahMetadata::new("Al-A'la", "الأعلى", "The Most High", "Maha Tinggi", Meccan),
    SurahMetadata::new("Al-Ghashiyah", "الغاشية", "The Overwhelming", "Peristiwa yang Meliputi", Meccan),
    SurahMetadata::new("Al-Fajr", "الفجر", "The Dawn", "Fajar", Meccan),
    SurahMetadata::new("Al-Balad", "البلد", "The City", "Negeri", Meccan),
    SurahMetadata::new("Ash-Shams", "الشمس", "The Sun", "Matahari", Meccan),
    SurahMetadata::new("Al-Layl", "الليل", "The Night", "Malam", Meccan),
    SurahMetadata::new("Ad-Duha", "الضحى", "The Morning Hours", "Waktu Duha", Meccan),
    SurahMetadata::new("Ash-Sharh", "الشرح", "The Consolation", "Kelapangan", Meccan),
    SurahMetadata::new("At-Tin", "التين", "The Fig", "Buah Tin", Meccan),
    SurahMetadata::new("Al-'Alaq", "العلق", "The Clot", "Segumpal Darah", Meccan),
    SurahMetadata::new("Al-Qadr", "القدر", "The Power, Fate", "Ketetapan", Meccan),
    SurahMetadata::new("Al-Bayyinah", "البينة", "The Evidence", "Bukti Nyata", Medinan),
    SurahMetadata::new("Az-Zalzalah", "الزلزلة", "The Earthquake", "Guncangan", Medinan),
    SurahMetadata::new("Al-'Adiyat", "العاديات", "The Chargers", "Kuda yang Berlari Kencang", Meccan),
    SurahMetadata::new("Al-Qari'ah", "القارعة", "The Calamity", "Malapetaka", Meccan),
    SurahMetadata::new("At-Takathur", "التكاثر", "Competition", "Bermegah-megahan", Meccan),
    SurahMetadata::new("Al-'Asr", "العصر", "The Declining Day, Epoch", "Masa", Meccan),
    SurahMetadata::new("Al-Humazah", "الهمزة", "The Traducer", "Pengumpat", Meccan),
    SurahMetadata::new("Al-Fil", "الفيل", "The Elephant", "Gajah", Meccan),
    SurahMetadata::new("Quraysh", "قريش", "Quraysh", "Quraisy", Meccan),
    SurahMetadata::new("Al-Ma'un", "الماعون", "Almsgiving", "Bantuan Kecil", Meccan),
    SurahMetadata::new("Al-Kawthar", "الكوثر", "Abundance", "Karunia yang Melimpah", Meccan),
    SurahMetadata::new("Al-Kafirun", "الكافرون", "The Disbelievers", "Orang-Orang Kafir", Meccan),
    SurahMetadata::new("An-Nasr", "النصر", "Divine Support", "Pertolongan Allah", Medinan),
    SurahMetadata::new("Al-Masad", "المسد", "The Palm Fibre", "Sabut Kurma", Meccan),
    SurahMetadata::new("Al-Ikhlas", "الإخلاص", "Sincerity", "Keikhlasan", Meccan),
    SurahMetadata::new("Al-Falaq", "الفلق", "The Dawn", "Fajar Menyingsing", Meccan),
    SurahMetadata::new("An-Nas", "الناس", "Mankind", "Manusia", Meccan),
];

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn provides_metadata_for_all_114_surahs() {
        assert_eq!(METADATA.len(), 114);

        let mut arabic_names = HashSet::new();
        for number in 1..=114 {
            let id = SurahId::try_from(number).unwrap();
            let entry = metadata(id);
            assert!(!name(id).trim().is_empty(), "missing Latin name for {id}");
            assert!(
                !entry.arabic_name.trim().is_empty(),
                "missing Arabic name for {id}"
            );
            assert!(
                arabic_names.insert(entry.arabic_name),
                "duplicate Arabic name for {id}"
            );
            assert!(
                !entry.meaning_en.trim().is_empty(),
                "missing English meaning for {id}"
            );
            assert!(
                !entry.meaning_id.trim().is_empty(),
                "missing Indonesian meaning for {id}"
            );
        }
    }

    #[test]
    fn looks_up_metadata_for_surahs_one_two_and_114() {
        for (number, latin, arabic, english, indonesian, revelation) in [
            (
                1,
                "Al-Fatihah",
                "الفاتحة",
                "The Opening",
                "Pembukaan",
                Meccan,
            ),
            (2, "Al-Baqarah", "البقرة", "The Cow", "Sapi Betina", Medinan),
            (114, "An-Nas", "الناس", "Mankind", "Manusia", Meccan),
        ] {
            let id = SurahId::try_from(number).unwrap();
            let entry = metadata(id);
            assert_eq!(name(id), latin, "Latin name for {id}");
            assert_eq!(entry.arabic_name, arabic, "Arabic name for {id}");
            assert_eq!(entry.meaning_en, english, "English meaning for {id}");
            assert_eq!(entry.meaning_id, indonesian, "Indonesian meaning for {id}");
            assert_eq!(
                entry.revelation, revelation,
                "revelation classification for {id}"
            );
        }
    }
}
