//! Interface language selection and translation helpers (English / French).

use std::sync::atomic::{AtomicU8, Ordering};

use flashfind_core::filetypes::Category;
use flashfind_core::ocr;
use serde::{Deserialize, Serialize};

/// Available user interface languages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    #[default]
    English,
    French,
}

impl Language {
    pub const ALL: [Language; 2] = [Language::English, Language::French];

    pub fn label(self) -> &'static str {
        match self {
            Language::English => "English",
            Language::French => "Français",
        }
    }

    pub fn as_u8(self) -> u8 {
        match self {
            Language::English => 0,
            Language::French => 1,
        }
    }

    pub fn from_u8(value: u8) -> Language {
        match value {
            1 => Language::French,
            _ => Language::English,
        }
    }
}

/// Thread-safe holder used by background desktop/tray threads to read the active UI language.
pub struct AtomicLanguage(AtomicU8);

impl AtomicLanguage {
    pub fn new(lang: Language) -> Self {
        Self(AtomicU8::new(lang.as_u8()))
    }

    pub fn get(&self) -> Language {
        Language::from_u8(self.0.load(Ordering::Relaxed))
    }

    pub fn set(&self, lang: Language) {
        self.0.store(lang.as_u8(), Ordering::Relaxed);
    }
}

/// Pick the English or French literal for the active language.
#[inline]
pub fn tr(lang: Language, en: &'static str, fr: &'static str) -> &'static str {
    match lang {
        Language::English => en,
        Language::French => fr,
    }
}

/// Human-readable label for a [`Category`] in the active language.
pub fn category_label(category: Category, lang: Language) -> &'static str {
    if lang == Language::English {
        return category.label();
    }
    match category {
        Category::Other => "Fichier",
        Category::Folder => "Dossier",
        Category::Document => "Document",
        Category::Pdf => "PDF",
        Category::Spreadsheet => "Feuille de calcul",
        Category::Presentation => "Présentation",
        Category::Text => "Texte",
        Category::Code => "Code",
        Category::Image => "Image",
        Category::Audio => "Audio",
        Category::Video => "Vidéo",
        Category::Archive => "Archive",
        Category::Executable => "Exécutable",
        Category::Ebook => "Livre numérique",
    }
}

/// Instructions for installing an OCR recognizer on this OS.
pub fn ocr_how_to_get_one(lang: Language) -> &'static str {
    if lang == Language::English {
        return ocr::how_to_get_one();
    }
    if cfg!(windows) {
        "Windows lit les langues pour lesquelles la « reconnaissance optique de caractères » \
         est installée (Paramètres, Heure et langue, Langue et région, puis les options d’une \
         langue). Tesseract fonctionne également une fois installé."
    } else if cfg!(target_os = "macos") {
        "macOS lit les documents numérisés nativement ; qu’il ne le fasse pas ici est inhabituel. \
         Tesseract fonctionne également une fois installé : brew install tesseract"
    } else {
        "Installez Tesseract et les données de vos langues, par exemple avec : \
         sudo apt install tesseract-ocr tesseract-ocr-fra \
         (Fedora : sudo dnf install tesseract ; Arch : sudo pacman -S tesseract tesseract-data-fra)"
    }
}

/// Localized name for an OCR language code.
pub fn ocr_language_name(code: &str, lang: Language) -> String {
    let en = ocr::language_name(code);
    if lang == Language::English {
        return en;
    }
    match en.as_str() {
        "Chinese (simplified)" => "Chinois (simplifié)".into(),
        "Chinese (traditional)" => "Chinois (traditionnel)".into(),
        "Afrikaans" => "Afrikaans".into(),
        "Arabic" => "Arabe".into(),
        "Bulgarian" => "Bulgare".into(),
        "Catalan" => "Catalan".into(),
        "Czech" => "Tchèque".into(),
        "Danish" => "Danois".into(),
        "German" => "Allemand".into(),
        "Greek" => "Grec".into(),
        "English" => "Anglais".into(),
        "Spanish" => "Espagnol".into(),
        "Estonian" => "Estonien".into(),
        "Finnish" => "Finnois".into(),
        "French" => "Français".into(),
        "Hebrew" => "Hébreu".into(),
        "Hindi" => "Hindi".into(),
        "Croatian" => "Croate".into(),
        "Hungarian" => "Hongrois".into(),
        "Indonesian" => "Indonésien".into(),
        "Italian" => "Italien".into(),
        "Japanese" => "Japonais".into(),
        "Korean" => "Coréen".into(),
        "Lithuanian" => "Lituanien".into(),
        "Latvian" => "Letton".into(),
        "Malay" => "Malais".into(),
        "Dutch" => "Néerlandais".into(),
        "Norwegian" => "Norvégien".into(),
        "Polish" => "Polonais".into(),
        "Portuguese" => "Portugais".into(),
        "Romanian" => "Roumain".into(),
        "Russian" => "Russe".into(),
        "Slovak" => "Slovaque".into(),
        "Slovenian" => "Slovène".into(),
        "Serbian" => "Serbe".into(),
        "Swedish" => "Suédois".into(),
        "Thai" => "Thaï".into(),
        "Turkish" => "Turc".into(),
        "Ukrainian" => "Ukrainien".into(),
        "Vietnamese" => "Vietnamien".into(),
        _ => en,
    }
}

/// French month name (1-based).
pub fn french_month(month: u32) -> &'static str {
    match month {
        1 => "janvier",
        2 => "février",
        3 => "mars",
        4 => "avril",
        5 => "mai",
        6 => "juin",
        7 => "juillet",
        8 => "août",
        9 => "septembre",
        10 => "octobre",
        11 => "novembre",
        12 => "décembre",
        _ => "",
    }
}
