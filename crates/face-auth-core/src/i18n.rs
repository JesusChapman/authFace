//! Lightweight localization for terminal authentication messages.
//!
//! Defaults to English (`Locale::En`) in code and supports Spanish (`es`),
//! Portuguese (`pt`), Chinese (`zh`), Russian (`ru`), and French (`fr`).

use std::env;
use std::fs;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Locale {
    En,
    Es,
    Pt,
    Zh,
    Ru,
    Fr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Messages {
    pub scanning: &'static str,
    pub retry: &'static str,
    pub failed: &'static str,
    pub success: &'static str,
}

const EN_MESSAGES: Messages = Messages {
    scanning: "Look at the camera to authenticate",
    retry: "Face not recognized, please try again",
    failed: "Error: Could not recognize face",
    success: "Face recognized",
};

const ES_MESSAGES: Messages = Messages {
    scanning: "Mire la cámara para autenticar",
    retry: "Rostro no reconocido, reintente nuevamente",
    failed: "Error: No se pudo reconocer el rostro",
    success: "Rostro reconocido",
};

const PT_MESSAGES: Messages = Messages {
    scanning: "Olhe para a câmera para autenticar",
    retry: "Rosto não reconhecido, tente novamente",
    failed: "Erro: Não foi possível reconhecer o rosto",
    success: "Rosto reconhecido",
};

const ZH_MESSAGES: Messages = Messages {
    scanning: "请看向摄像头以进行身份验证",
    retry: "未识别到人脸，请重试",
    failed: "错误：无法识别人脸",
    success: "人脸已识别",
};

const RU_MESSAGES: Messages = Messages {
    scanning: "Посмотрите на камеру для аутентификации",
    retry: "Лицо не распознано, повторите попытку",
    failed: "Ошибка: Не удалось распознать лицо",
    success: "Лицо распознано",
};

const FR_MESSAGES: Messages = Messages {
    scanning: "Regardez la caméra pour vous authentifier",
    retry: "Visage non reconnu, veuillez réessayer",
    failed: "Erreur : Impossible de reconnaître le visage",
    success: "Visage reconnu",
};

impl Locale {
    pub fn messages(self) -> Messages {
        match self {
            Locale::En => EN_MESSAGES,
            Locale::Es => ES_MESSAGES,
            Locale::Pt => PT_MESSAGES,
            Locale::Zh => ZH_MESSAGES,
            Locale::Ru => RU_MESSAGES,
            Locale::Fr => FR_MESSAGES,
        }
    }

    /// Parse a POSIX locale tag such as `"es_CO.UTF-8"`, `"pt-BR"`, or `"fr"`.
    /// Returns `None` for empty, `"C"`, `"POSIX"`, or unsupported languages.
    pub fn from_tag(tag: &str) -> Option<Self> {
        let trimmed = tag.trim().trim_matches('"').trim_matches('\'');
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("C") || trimmed.starts_with("C.") || trimmed.eq_ignore_ascii_case("POSIX") {
            return None;
        }
        let primary = trimmed
            .split(['.', '@', '_', '-', ':'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        match primary.as_str() {
            "en" => Some(Locale::En),
            "es" => Some(Locale::Es),
            "pt" => Some(Locale::Pt),
            "zh" => Some(Locale::Zh),
            "ru" => Some(Locale::Ru),
            "fr" => Some(Locale::Fr),
            _ => None,
        }
    }

    /// Detect the active locale from standard environment variables, falling
    /// back to `/etc/locale.conf` (important under `sudo` / `pam_exec`, which
    /// often strip `LANG` from the environment) and finally to English.
    pub fn detect() -> Self {
        for var in ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"] {
            if let Ok(val) = env::var(var) {
                if let Some(locale) = parse_locale_list(&val) {
                    return locale;
                }
            }
        }
        if let Ok(contents) = fs::read_to_string("/etc/locale.conf") {
            if let Some(locale) = parse_locale_conf(&contents) {
                return locale;
            }
        }
        Locale::En
    }
}

fn parse_locale_list(value: &str) -> Option<Locale> {
    value.split(':').find_map(Locale::from_tag)
}

fn parse_locale_conf(contents: &str) -> Option<Locale> {
    for key in ["LC_ALL=", "LC_MESSAGES=", "LANG="] {
        for line in contents.lines() {
            let line = line.trim();
            if line.starts_with('#') {
                continue;
            }
            if let Some(val) = line.strip_prefix(key) {
                if let Some(locale) = Locale::from_tag(val) {
                    return Some(locale);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_supported_locale_tags() {
        assert_eq!(Locale::from_tag("en_US.UTF-8"), Some(Locale::En));
        assert_eq!(Locale::from_tag("es_CO.UTF-8"), Some(Locale::Es));
        assert_eq!(Locale::from_tag("pt_BR.UTF-8"), Some(Locale::Pt));
        assert_eq!(Locale::from_tag("zh_CN.UTF-8"), Some(Locale::Zh));
        assert_eq!(Locale::from_tag("ru_RU.UTF-8"), Some(Locale::Ru));
        assert_eq!(Locale::from_tag("fr_FR.UTF-8"), Some(Locale::Fr));
        assert_eq!(Locale::from_tag("\"es_ES.UTF-8\""), Some(Locale::Es));
    }

    #[test]
    fn ignores_posix_and_unknown_tags() {
        assert_eq!(Locale::from_tag(""), None);
        assert_eq!(Locale::from_tag("C"), None);
        assert_eq!(Locale::from_tag("C.UTF-8"), None);
        assert_eq!(Locale::from_tag("POSIX"), None);
        assert_eq!(Locale::from_tag("de_DE.UTF-8"), None);
    }

    #[test]
    fn parses_language_fallback_list() {
        assert_eq!(parse_locale_list("de_DE:pt_BR:en_US"), Some(Locale::Pt));
        assert_eq!(parse_locale_list("ja_JP:C"), None);
    }

    #[test]
    fn parses_etc_locale_conf() {
        let conf = "# system locale\nLANG=\"es_CO.UTF-8\"\n";
        assert_eq!(parse_locale_conf(conf), Some(Locale::Es));

        let override_conf = "LANG=en_US.UTF-8\nLC_MESSAGES=fr_FR.UTF-8\n";
        assert_eq!(parse_locale_conf(override_conf), Some(Locale::Fr));
    }
}
