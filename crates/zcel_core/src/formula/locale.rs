//! Formulas as people type them in their own language.
//!
//! Formulas are stored, evaluated and saved in one invariant form, the
//! en-US one (`=SUM(1.5,A1)`, `{1,2;3,4}`). Where a language writes
//! decimals with a comma, Excel shows and takes them in that language's
//! form instead: `=SUMME(1,5;A1)`, arguments split by `;`, array columns
//! by `.` or `\`, and function names, `TRUE`/`FALSE` and error values in
//! that language. [`FormulaLocale`] translates between the two at the
//! editing boundary only: [`FormulaLocale::localize`] for what the editor
//! and formula bar show, [`FormulaLocale::delocalize`] for what the user
//! commits. Text in quotes, sheet names, defined names and the column
//! names of structured references are never translated.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::OnceLock;

use super::editing::{self, CallContext, RefSpan};
use super::locale_names;
use crate::CellError;

/// A language (and country) whose way of writing formulas zcel knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FormulaLocale {
    /// The invariant form, as files store formulas.
    #[default]
    EnUs,
    DeDe,
    FrFr,
    EsEs,
    ItIt,
    NlNl,
    PtPt,
    PtBr,
    SvSe,
    DaDk,
    NbNo,
    FiFi,
    PlPl,
    RuRu,
    CsCz,
    HuHu,
    TrTr,
    JaJp,
    ZhCn,
    KoKr,
}

/// The separators of one way of writing formulas. The first of `cols` and
/// `rows` is the one written; the others are taken too when typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Seps {
    decimal: char,
    list: char,
    cols: &'static [char],
    rows: &'static [char],
}

const INVARIANT: Seps = Seps {
    decimal: '.',
    list: ',',
    cols: &[','],
    rows: &[';'],
};

/// Languages with a decimal comma separate arguments with `;`. Array
/// columns are split by `.` in German and French and by `\` elsewhere,
/// as Microsoft's articles on array constants show in each language;
/// both are taken when typed, as neither can mean anything else inside
/// braces there.
const COMMA_DOT: Seps = Seps {
    decimal: ',',
    list: ';',
    cols: &['.', '\\'],
    rows: &[';'],
};

const COMMA_BACKSLASH: Seps = Seps {
    decimal: ',',
    list: ';',
    cols: &['\\', '.'],
    rows: &[';'],
};

/// Turkish splits array columns by `;` and rows by `\`, as the examples
/// of Microsoft's Turkish articles on array constants
/// (`{1;2;3;4\5;6;7;8\9;10;11;12}`) and FVSCHEDULE (`{0,09;0,11;0,1}`)
/// write them. Not checked against a Turkish Excel.
const COMMA_SEMICOLON: Seps = Seps {
    decimal: ',',
    list: ';',
    cols: &[';'],
    rows: &['\\'],
};

/// Error values as Excel writes them in a language: (invariant, local).
type Errors = &'static [(&'static str, &'static str)];

// All of these are from the table in Microsoft's article on ERROR.TYPE in
// each language (#NULL! to #GETTING_DATA) and, for #SPILL! and #CALC!,
// from the headings of Microsoft's articles on correcting them, taken
// where the article's text uses the same value. Czech's ERROR.TYPE table
// leaves #REF!, #NUM! and #N/A in English where those articles give them
// in Czech, and the articles' are taken. Where LibreOffice's translations
// differ, Microsoft's are taken (`tools/formula_names/disagreements.tsv`).
const DE_ERRORS: Errors = &[
    ("#VALUE!", "#WERT!"),
    ("#REF!", "#BEZUG!"),
    ("#NUM!", "#ZAHL!"),
    ("#N/A", "#NV"),
    ("#GETTING_DATA", "#DATEN_ABRUFEN"),
    ("#SPILL!", "#ÜBERLAUF!"),
];
const FR_ERRORS: Errors = &[
    ("#NULL!", "#NUL!"),
    ("#VALUE!", "#VALEUR!"),
    ("#NAME?", "#NOM?"),
    ("#NUM!", "#NOMBRE!"),
    ("#GETTING_DATA", "#CHARGEMENT_DONNEES"),
    ("#SPILL!", "#PROPAGATION!"),
];
const ES_ERRORS: Errors = &[
    ("#NULL!", "#¡NULO!"),
    ("#DIV/0!", "#¡DIV/0!"),
    ("#VALUE!", "#¡VALOR!"),
    ("#REF!", "#¡REF!"),
    ("#NAME?", "#¿NOMBRE?"),
    ("#NUM!", "#¡NUM!"),
    ("#GETTING_DATA", "#OBTENIENDO_DATOS"),
    ("#SPILL!", "#DESBORDAMIENTO!"),
];
const IT_ERRORS: Errors = &[
    ("#NULL!", "#NULLO!"),
    ("#VALUE!", "#VALORE!"),
    ("#REF!", "#RIF!"),
    ("#NAME?", "#NOME?"),
    ("#N/A", "#N/D"),
    ("#GETTING_DATA", "#ESTRAZIONE_DATI_IN_CORSO"),
    ("#SPILL!", "#ESPANSIONE!"),
];
const NL_ERRORS: Errors = &[
    ("#NULL!", "#LEEG!"),
    ("#DIV/0!", "#DEEL/0!"),
    ("#VALUE!", "#WAARDE!"),
    ("#REF!", "#VERW!"),
    ("#NAME?", "#NAAM?"),
    ("#NUM!", "#GETAL!"),
    ("#N/A", "#N/B"),
    ("#GETTING_DATA", "#GEGEVENS_OPHALEN"),
    ("#SPILL!", "#OVERLOPEN!"),
    ("#CALC!", "#BEREKENEN!"),
];
const PT_ERRORS: Errors = &[
    ("#NULL!", "#NULO!"),
    ("#VALUE!", "#VALOR!"),
    ("#NAME?", "#NOME?"),
    ("#NUM!", "#NÚM!"),
    ("#N/A", "#N/D"),
    ("#GETTING_DATA", "#OBTER_DADOS"),
    ("#SPILL!", "#TRANSPOSIÇÃO!"),
];
const PT_BR_ERRORS: Errors = &[
    ("#NULL!", "#NULO!"),
    ("#VALUE!", "#VALOR!"),
    ("#NAME?", "#NOME?"),
    ("#NUM!", "#NÚM!"),
    ("#N/A", "#N/D"),
    ("#SPILL!", "#DESPEJAR!"),
];
const SV_ERRORS: Errors = &[
    ("#NULL!", "#SKÄRNING!"),
    ("#DIV/0!", "#DIVISION/0!"),
    ("#VALUE!", "#VÄRDEFEL!"),
    ("#REF!", "#REFERENS!"),
    ("#NAME?", "#NAMN?"),
    ("#NUM!", "#OGILTIGT!"),
    ("#N/A", "#SAKNAS!"),
    ("#GETTING_DATA", "#HÄMTAR_DATA"),
];
const DA_ERRORS: Errors = &[
    ("#NULL!", "#NUL!"),
    ("#DIV/0!", "#DIVISION/0!"),
    ("#VALUE!", "#VÆRDI!"),
    ("#REF!", "#REFERENCE!"),
    ("#NAME?", "#NAVN?"),
    ("#N/A", "#I/T"),
    ("#GETTING_DATA", "#HENTER_DATA"),
    ("#SPILL!", "#OVERLØB!"),
    ("#CALC!", "#BEREGN!"),
];
const NB_ERRORS: Errors = &[
    ("#VALUE!", "#VERDI!"),
    ("#NAME?", "#NAVN?"),
    ("#N/A", "#I/T"),
    ("#GETTING_DATA", "#HENTER_DATA"),
    ("#SPILL!", "#OVERFLYT!"),
    ("#CALC!", "#BEREGN!"),
];
const FI_ERRORS: Errors = &[
    ("#NULL!", "#TYHJÄ!"),
    ("#DIV/0!", "#JAKO/0!"),
    ("#VALUE!", "#ARVO!"),
    ("#REF!", "#VIITTAUS!"),
    ("#NAME?", "#NIMI?"),
    ("#NUM!", "#LUKU!"),
    ("#N/A", "#PUUTTUU!"),
    ("#GETTING_DATA", "#HAETAAN_TIETOJA"),
    ("#SPILL!", "#LEVITTYMINEN!"),
];
const PL_ERRORS: Errors = &[
    ("#NULL!", "#ZERO!"),
    ("#DIV/0!", "#DZIEL/0!"),
    ("#VALUE!", "#ARG!"),
    ("#REF!", "#ADR!"),
    ("#NAME?", "#NAZWA?"),
    ("#NUM!", "#LICZBA!"),
    ("#N/A", "#N/D!"),
    ("#GETTING_DATA", "#POBIERANIE_DANYCH"),
    ("#SPILL!", "#ROZLANIE!"),
    ("#CALC!", "#OBL!"),
];
const RU_ERRORS: Errors = &[
    ("#NULL!", "#ПУСТО!"),
    ("#DIV/0!", "#ДЕЛ/0!"),
    ("#VALUE!", "#ЗНАЧ!"),
    ("#REF!", "#ССЫЛ!"),
    ("#NAME?", "#ИМЯ?"),
    ("#NUM!", "#ЧИСЛО!"),
    ("#N/A", "#Н/Д"),
    ("#GETTING_DATA", "#ОЖИДАНИЕ_ДАННЫХ"),
    ("#SPILL!", "#ПЕРЕНОС!"),
];
const CS_ERRORS: Errors = &[
    ("#VALUE!", "#HODNOTA!"),
    ("#REF!", "#ODKAZ!"),
    ("#NAME?", "#NÁZEV?"),
    ("#NUM!", "#ČÍSLO!"),
    ("#N/A", "#NENÍ_K_DISPOZICI"),
    ("#GETTING_DATA", "#NAČÍTÁNÍ_DAT"),
    ("#SPILL!", "#PRESAH!"),
    ("#CALC!", "#VÝPOČET!"),
];
const HU_ERRORS: Errors = &[
    ("#NULL!", "#NULLA!"),
    ("#DIV/0!", "#ZÉRÓOSZTÓ!"),
    ("#VALUE!", "#ÉRTÉK!"),
    ("#REF!", "#HIV!"),
    ("#NAME?", "#NÉV?"),
    ("#NUM!", "#SZÁM!"),
    ("#N/A", "#HIÁNYZIK"),
    ("#GETTING_DATA", "#VÁRAKOZÁS_ADATRA"),
];
const TR_ERRORS: Errors = &[
    ("#NULL!", "#BOŞ!"),
    ("#DIV/0!", "#SAYI/0!"),
    ("#VALUE!", "#DEĞER!"),
    ("#REF!", "#BAŞV!"),
    ("#NAME?", "#AD?"),
    ("#NUM!", "#SAYI!"),
    ("#N/A", "#YOK"),
    ("#GETTING_DATA", "#VERİ_ALINIYOR"),
    ("#SPILL!", "#TAŞMA!"),
    ("#CALC!", "#HESAPLA!"),
];

impl FormulaLocale {
    pub const ALL: [Self; 20] = [
        Self::EnUs,
        Self::DeDe,
        Self::FrFr,
        Self::EsEs,
        Self::ItIt,
        Self::NlNl,
        Self::PtPt,
        Self::PtBr,
        Self::SvSe,
        Self::DaDk,
        Self::NbNo,
        Self::FiFi,
        Self::PlPl,
        Self::RuRu,
        Self::CsCz,
        Self::HuHu,
        Self::TrTr,
        Self::JaJp,
        Self::ZhCn,
        Self::KoKr,
    ];

    /// The BCP 47 tag, `de-DE`.
    pub const fn tag(self) -> &'static str {
        match self {
            Self::EnUs => "en-US",
            Self::DeDe => "de-DE",
            Self::FrFr => "fr-FR",
            Self::EsEs => "es-ES",
            Self::ItIt => "it-IT",
            Self::NlNl => "nl-NL",
            Self::PtPt => "pt-PT",
            Self::PtBr => "pt-BR",
            Self::SvSe => "sv-SE",
            Self::DaDk => "da-DK",
            Self::NbNo => "nb-NO",
            Self::FiFi => "fi-FI",
            Self::PlPl => "pl-PL",
            Self::RuRu => "ru-RU",
            Self::CsCz => "cs-CZ",
            Self::HuHu => "hu-HU",
            Self::TrTr => "tr-TR",
            Self::JaJp => "ja-JP",
            Self::ZhCn => "zh-CN",
            Self::KoKr => "ko-KR",
        }
    }

    /// The language's name in English, for menus.
    pub const fn name(self) -> &'static str {
        match self {
            Self::EnUs => "English",
            Self::DeDe => "German",
            Self::FrFr => "French",
            Self::EsEs => "Spanish",
            Self::ItIt => "Italian",
            Self::NlNl => "Dutch",
            Self::PtPt => "Portuguese (Portugal)",
            Self::PtBr => "Portuguese (Brazil)",
            Self::SvSe => "Swedish",
            Self::DaDk => "Danish",
            Self::NbNo => "Norwegian",
            Self::FiFi => "Finnish",
            Self::PlPl => "Polish",
            Self::RuRu => "Russian",
            Self::CsCz => "Czech",
            Self::HuHu => "Hungarian",
            Self::TrTr => "Turkish",
            Self::JaJp => "Japanese",
            Self::ZhCn => "Chinese",
            Self::KoKr => "Korean",
        }
    }

    /// The locale for a language tag as systems give it: `de-DE`,
    /// `de_AT.UTF-8`, `fr`, `pt_BR`. Countries other than those listed
    /// take their language's form, and English ones the invariant form.
    /// `None` for a language zcel does not know, or `C`/`POSIX`.
    pub fn from_tag(tag: &str) -> Option<Self> {
        let tag = tag.split(['.', '@']).next().unwrap_or_default();
        let mut parts = tag.split(['-', '_']);
        let lang = parts.next()?.to_ascii_lowercase();
        let rest: Vec<String> = parts.map(str::to_ascii_uppercase).collect();
        Some(match lang.as_str() {
            "en" => Self::EnUs,
            "de" => Self::DeDe,
            "fr" => Self::FrFr,
            "es" => Self::EsEs,
            "it" => Self::ItIt,
            "nl" => Self::NlNl,
            "pt" if rest.iter().any(|r| r == "BR") => Self::PtBr,
            "pt" => Self::PtPt,
            "sv" => Self::SvSe,
            "da" => Self::DaDk,
            "nb" | "nn" | "no" => Self::NbNo,
            "fi" => Self::FiFi,
            "pl" => Self::PlPl,
            "ru" => Self::RuRu,
            "cs" => Self::CsCz,
            "hu" => Self::HuHu,
            "tr" => Self::TrTr,
            "ja" => Self::JaJp,
            "zh" => Self::ZhCn,
            "ko" => Self::KoKr,
            _ => return None,
        })
    }

    fn seps(self) -> Seps {
        match self {
            Self::EnUs | Self::JaJp | Self::ZhCn | Self::KoKr => INVARIANT,
            Self::DeDe | Self::FrFr => COMMA_DOT,
            Self::TrTr => COMMA_SEMICOLON,
            _ => COMMA_BACKSLASH,
        }
    }

    /// Excel's names for this language's functions, as (English,
    /// localised) pairs sorted by the English name.
    fn name_table(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::DeDe => locale_names::DE,
            Self::FrFr => locale_names::FR,
            Self::EsEs => locale_names::ES,
            Self::ItIt => locale_names::IT,
            Self::NlNl => locale_names::NL,
            Self::PtPt => locale_names::PT,
            Self::PtBr => locale_names::PT_BR,
            Self::SvSe => locale_names::SV,
            Self::DaDk => locale_names::DA,
            Self::NbNo => locale_names::NB,
            Self::FiFi => locale_names::FI,
            Self::PlPl => locale_names::PL,
            Self::RuRu => locale_names::RU,
            Self::CsCz => locale_names::CS,
            Self::HuHu => locale_names::HU,
            Self::TrTr => locale_names::TR,
            // Excel keeps the English names in Japanese, Chinese and
            // Korean.
            Self::EnUs | Self::JaJp | Self::ZhCn | Self::KoKr => &[],
        }
    }

    fn errors(self) -> Errors {
        match self {
            Self::DeDe => DE_ERRORS,
            Self::FrFr => FR_ERRORS,
            Self::EsEs => ES_ERRORS,
            Self::ItIt => IT_ERRORS,
            Self::NlNl => NL_ERRORS,
            Self::PtPt => PT_ERRORS,
            Self::PtBr => PT_BR_ERRORS,
            Self::SvSe => SV_ERRORS,
            Self::DaDk => DA_ERRORS,
            Self::NbNo => NB_ERRORS,
            Self::FiFi => FI_ERRORS,
            Self::PlPl => PL_ERRORS,
            Self::RuRu => RU_ERRORS,
            Self::CsCz => CS_ERRORS,
            Self::HuHu => HU_ERRORS,
            Self::TrTr => TR_ERRORS,
            Self::EnUs | Self::JaJp | Self::ZhCn | Self::KoKr => &[],
        }
    }

    /// An error value as this language writes it, in cells and formulas:
    /// `#NV` for `#N/A` in German.
    pub fn error_value(self, error: CellError) -> &'static str {
        let invariant = error.as_str();
        self.errors()
            .iter()
            .find(|(en, _)| *en == invariant)
            .map_or(invariant, |(_, local)| local)
    }

    /// Whether formulas read the same here as in the invariant form.
    pub fn is_invariant(self) -> bool {
        self.seps() == INVARIANT && self.name_table().is_empty() && self.errors().is_empty()
    }

    pub fn decimal_separator(self) -> char {
        self.seps().decimal
    }

    /// Between a function's arguments (and the union operator).
    pub fn list_separator(self) -> char {
        self.seps().list
    }

    /// Between the columns of an array constant.
    pub fn array_column_separator(self) -> char {
        self.seps().cols[0]
    }

    /// Between the rows of an array constant.
    pub fn array_row_separator(self) -> char {
        self.seps().rows[0]
    }

    fn tables(self) -> &'static Tables {
        static CACHE: [OnceLock<Tables>; FormulaLocale::ALL.len()] =
            [const { OnceLock::new() }; FormulaLocale::ALL.len()];
        CACHE[self as usize].get_or_init(|| Tables::new(self))
    }

    /// Formula text (after the `=`) in the invariant form, as this
    /// language writes it.
    pub fn localize(self, src: &str) -> Cow<'_, str> {
        if self.is_invariant() {
            return Cow::Borrowed(src);
        }
        Cow::Owned(convert(
            src,
            INVARIANT,
            self.seps(),
            Names::ToLocal(self.tables()),
        ))
    }

    /// Formula text (after the `=`) as this language writes it, in the
    /// invariant form. Names and values typed in English are taken too.
    pub fn delocalize(self, src: &str) -> Cow<'_, str> {
        if self.is_invariant() {
            return Cow::Borrowed(src);
        }
        Cow::Owned(convert(
            src,
            self.seps(),
            INVARIANT,
            Names::ToInvariant(self.tables()),
        ))
    }

    /// A cell's input as the editor shows it: a formula (`=…`, or an
    /// array formula shown as `{=…}`) localised, anything else as it is.
    pub fn localize_input(self, input: &str) -> Cow<'_, str> {
        if let Some(src) = input.strip_prefix('=') {
            return match self.localize(src) {
                Cow::Borrowed(_) => Cow::Borrowed(input),
                Cow::Owned(s) => Cow::Owned(format!("={s}")),
            };
        }
        if let Some(src) = input.strip_prefix("{=").and_then(|s| s.strip_suffix('}')) {
            return match self.localize(src) {
                Cow::Borrowed(_) => Cow::Borrowed(input),
                Cow::Owned(s) => Cow::Owned(format!("{{={s}}}")),
            };
        }
        Cow::Borrowed(input)
    }

    /// What the user typed, as a cell's input: a formula in the
    /// invariant form, anything else as it is.
    pub fn delocalize_input(self, typed: &str) -> Cow<'_, str> {
        match typed.strip_prefix('=') {
            Some(src) => match self.delocalize(src) {
                Cow::Borrowed(_) => Cow::Borrowed(typed),
                Cow::Owned(s) => Cow::Owned(format!("={s}")),
            },
            None => Cow::Borrowed(typed),
        }
    }

    /// The items of a list typed into a validation rule, `a,b,c` as files
    /// keep them, as this language separates them: `a;b;c` where
    /// arguments are split by `;`.
    pub fn localize_list(self, items: &str) -> Cow<'_, str> {
        match self.list_separator() {
            ',' => Cow::Borrowed(items),
            sep => Cow::Owned(items.replace(',', &sep.to_string())),
        }
    }

    /// A validation list typed with this language's separator, as files
    /// keep it. A `,` typed between items is taken as well.
    pub fn delocalize_list(self, typed: &str) -> Cow<'_, str> {
        match self.list_separator() {
            ',' => Cow::Borrowed(typed),
            sep => Cow::Owned(typed.replace(sep, ",")),
        }
    }

    /// A function's name in this language, from its English one.
    pub fn function_name(self, invariant: &str) -> &str {
        let upper = invariant.to_ascii_uppercase();
        match self.tables().to_local.get(upper.as_str()) {
            Some(local) => local,
            None => invariant,
        }
    }

    /// A name as completion and lookups compare it, whatever case it was
    /// typed in: `indis` and `İNDİS` alike.
    pub fn fold_name(name: &str) -> String {
        fold(name)
    }

    /// A function's English name from its name in this language (in any
    /// case), or `None` when this language has no such name.
    pub fn invariant_function_name(self, local: &str) -> Option<&'static str> {
        self.tables().to_invariant.get(&fold(local)).copied()
    }

    /// Every worksheet function's name in this language, sorted.
    pub fn function_names(self) -> &'static [&'static str] {
        if self.name_table().is_empty() {
            return editing::function_names();
        }
        &self.tables().names
    }

    /// Localised formula text (after the `=`) with this language's
    /// separators and decimal commas put in their invariant form, and
    /// nothing else changed. Every change is one ASCII character for
    /// another, so positions in it are positions in `src`: the editing
    /// helpers read it to find references and calls in what is typed.
    fn analysis_form(self, src: &str) -> Cow<'_, str> {
        if self.seps() == INVARIANT {
            return Cow::Borrowed(src);
        }
        Cow::Owned(convert(src, self.seps(), INVARIANT, Names::Keep))
    }

    /// [`editing::reference_spans`] for formula text as this language
    /// writes it.
    pub fn reference_spans(self, src: &str) -> Vec<RefSpan> {
        editing::reference_spans(&self.analysis_form(src))
    }

    /// [`editing::toggle_absolute`] for formula text as this language
    /// writes it.
    pub fn toggle_absolute(self, src: &str, cursor: usize) -> Option<(String, usize)> {
        let form = self.analysis_form(src);
        let (out, caret) = editing::toggle_absolute(&form, cursor)?;
        // Only the reference changed: keep the text around it as typed.
        let (a, b) = (form.as_bytes(), out.as_bytes());
        let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
        let max_suffix = a.len().min(b.len()) - prefix;
        let suffix = a
            .iter()
            .rev()
            .zip(b.iter().rev())
            .take(max_suffix)
            .take_while(|(x, y)| x == y)
            .count();
        let text = format!(
            "{}{}{}",
            &src[..prefix],
            &out[prefix..out.len() - suffix],
            &src[src.len() - suffix..]
        );
        Some((text, caret))
    }

    /// [`editing::call_context`] for formula text as this language
    /// writes it; the name is the function's English one.
    pub fn call_context(self, src: &str, cursor: usize) -> Option<CallContext> {
        let mut call = editing::call_context(&self.analysis_form(src), cursor)?;
        // The name came upper-cased in ASCII only: find it as typed.
        if let Some(name) = self.invariant_function_name(&call.name) {
            call.name = name.to_owned();
        }
        Some(call)
    }

    /// [`editing::name_prefix_at`] for formula text as this language
    /// writes it.
    pub fn name_prefix_at(self, src: &str, cursor: usize) -> Option<Range<usize>> {
        editing::name_prefix_at(&self.analysis_form(src), cursor)
    }
}

/// One language's names, indexed both ways.
struct Tables {
    /// English (upper case) to localised.
    to_local: HashMap<&'static str, &'static str>,
    /// Localised (upper case) to English.
    to_invariant: HashMap<String, &'static str>,
    /// Every function's name here, sorted.
    names: Vec<&'static str>,
    errors: Errors,
}

impl Tables {
    fn new(locale: FormulaLocale) -> Self {
        let table = locale.name_table();
        let to_local: HashMap<_, _> = table.iter().copied().collect();
        let to_invariant = table.iter().map(|&(en, local)| (fold(local), en)).collect();
        let mut names: Vec<&'static str> = editing::function_names()
            .iter()
            .map(|&en| to_local.get(en).copied().unwrap_or(en))
            .collect();
        names.sort_unstable();
        Self {
            to_local,
            to_invariant,
            names,
            errors: locale.errors(),
        }
    }
}

/// Which way names go while converting.
#[derive(Clone, Copy)]
enum Names {
    ToLocal(&'static Tables),
    ToInvariant(&'static Tables),
    /// Leave names and error values as they are.
    Keep,
}

impl Names {
    /// The name to write for a function called `name`.
    fn function(self, name: &str) -> Option<&'static str> {
        match self {
            Self::ToLocal(t) => t.to_local.get(name.to_ascii_uppercase().as_str()).copied(),
            Self::ToInvariant(t) => t.to_invariant.get(&fold(name)).copied(),
            Self::Keep => None,
        }
    }

    /// The word to write for `name` when it is not a call: only `TRUE`
    /// and `FALSE` are translated.
    fn word(self, name: &str) -> Option<&'static str> {
        let out = self.function(name)?;
        let invariant = match self {
            Self::ToLocal(_) => name,
            _ => out,
        };
        (invariant.eq_ignore_ascii_case("TRUE") || invariant.eq_ignore_ascii_case("FALSE"))
            .then_some(out)
    }

    /// The error value starting `rest` (with `#`), if this language
    /// writes it differently: its length in `rest` and what to write.
    fn error(self, rest: &str) -> Option<(usize, &'static str)> {
        let (t, to_local) = match self {
            Self::ToLocal(t) => (t, true),
            Self::ToInvariant(t) => (t, false),
            Self::Keep => return None,
        };
        t.errors
            .iter()
            .map(|&(en, local)| if to_local { (en, local) } else { (local, en) })
            .filter_map(|(from, to)| starts_with_ignoring_case(rest, from).map(|n| (n, to)))
            .max_by_key(|(n, _)| *n)
    }
}

/// A name or error value as it is looked up, whatever its case: upper
/// case, with Turkish's dotted capital I taken for I, as Excel takes
/// `indis` (and `ındıs`) for `İNDİS`.
fn fold(s: &str) -> String {
    s.chars().flat_map(fold_char).collect()
}

/// [`fold`] for one character. The dot that lower-casing `İ` leaves
/// after the `i` goes.
fn fold_char(c: char) -> impl Iterator<Item = char> {
    c.to_uppercase()
        .map(|u| if u == 'İ' { 'I' } else { u })
        .filter(|&u| u != '\u{307}')
}

/// The length in `s` of `prefix` when `s` starts with it, ignoring case
/// as [`fold`] does.
fn starts_with_ignoring_case(s: &str, prefix: &str) -> Option<usize> {
    let mut want = prefix.chars().flat_map(fold_char).peekable();
    let mut len = 0;
    for c in s.chars() {
        if want.peek().is_none() {
            break;
        }
        for u in fold_char(c) {
            if want.next() != Some(u) {
                return None;
            }
        }
        len += c.len_utf8();
    }
    want.peek().is_none().then_some(len)
}

/// The end of the quoted run starting at `start` (a `"` string or a `'`
/// sheet name; a doubled quote stays inside), or the end of `src`.
fn quoted_end(src: &str, start: usize, quote: u8) -> usize {
    let bytes = src.as_bytes();
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == quote {
            if bytes.get(i + 1) == Some(&quote) {
                i += 2;
                continue;
            }
            return i + 1;
        }
        i += 1;
    }
    bytes.len()
}

/// The end of the number starting at `start`: digits, one decimal
/// separator, and an exponent.
fn number_end(src: &str, start: usize, decimal: char) -> usize {
    let bytes = src.as_bytes();
    let digits = |mut i: usize| {
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        i
    };
    let mut i = digits(start);
    if src[i..].starts_with(decimal) {
        i = digits(i + decimal.len_utf8());
    }
    if matches!(bytes.get(i), Some(b'e' | b'E')) {
        let mut j = i + 1;
        if matches!(bytes.get(j), Some(b'+' | b'-')) {
            j += 1;
        }
        if bytes.get(j).is_some_and(u8::is_ascii_digit) {
            i = digits(j);
        }
    }
    i
}

/// Converts formula text written with `from`'s separators into `to`'s,
/// with `names` deciding what happens to function names, `TRUE`/`FALSE`
/// and error values.
fn convert(src: &str, from: Seps, to: Seps, names: Names) -> String {
    let mut out = String::with_capacity(src.len() + 8);
    // Open `(` and `{`: separators inside braces split an array.
    let mut open: Vec<char> = Vec::new();
    let mut i = 0;
    while let Some(c) = src[i..].chars().next() {
        let in_array = open.last() == Some(&'{');
        let rest = &src[i..];
        let next_is_digit = |k: usize| rest[k..].starts_with(|d: char| d.is_ascii_digit());
        match c {
            '"' | '\'' => {
                let end = quoted_end(src, i, c as u8);
                out.push_str(&src[i..end]);
                i = end;
                continue;
            }
            '[' => {
                i = convert_brackets(src, i, from.list, to.list, &mut out);
                continue;
            }
            '(' | '{' => open.push(c),
            ')' | '}' => {
                open.pop();
            }
            '#' => {
                if let Some((len, name)) = names.error(rest) {
                    out.push_str(name);
                    i += len;
                    continue;
                }
            }
            _ if c.is_ascii_digit() || (c == from.decimal && next_is_digit(c.len_utf8())) => {
                let end = number_end(src, i, from.decimal);
                for ch in src[i..end].chars() {
                    out.push(if ch == from.decimal { to.decimal } else { ch });
                }
                i = end;
                continue;
            }
            _ if in_array && from.cols.contains(&c) => {
                out.push(to.cols[0]);
                i += c.len_utf8();
                continue;
            }
            _ if in_array && from.rows.contains(&c) => {
                out.push(to.rows[0]);
                i += c.len_utf8();
                continue;
            }
            _ if !in_array && c == from.list => {
                out.push(to.list);
                i += c.len_utf8();
                continue;
            }
            _ if c.is_alphabetic() || c == '_' || c == '$' => {
                // Inside an array a `.` may split columns, and only
                // constants go there, so names end before one.
                let dot_splits = in_array && (from.cols.contains(&'.') || from.rows.contains(&'.'));
                let end = rest
                    .find(|ch: char| {
                        !(ch.is_alphanumeric()
                            || ch == '_'
                            || ch == '$'
                            || (ch == '.' && !dot_splits))
                    })
                    .map_or(src.len(), |n| i + n);
                let name = &src[i..end];
                let after = &src[end..];
                i = end;
                if after.starts_with('!') || after.starts_with('[') {
                    // A sheet or table name.
                    out.push_str(name);
                    continue;
                }
                if let Some(second) = after.strip_prefix(':') {
                    // `Sheet1:Sheet3!A1`.
                    let len = second
                        .find(|ch: char| !(ch.is_alphanumeric() || matches!(ch, '_' | '.')))
                        .unwrap_or(second.len());
                    if len > 0 && second[len..].starts_with('!') {
                        out.push_str(name);
                        out.push(':');
                        out.push_str(&second[..len]);
                        i = end + 1 + len;
                        continue;
                    }
                }
                let translated = if after.starts_with('(') {
                    names.function(name)
                } else {
                    names.word(name)
                };
                out.push_str(translated.unwrap_or(name));
                continue;
            }
            _ => {}
        }
        out.push(c);
        i += c.len_utf8();
    }
    out
}

/// Copies the bracket group at `start` (a structured reference's items or
/// a workbook number) to `out`, nested brackets and `'` escapes included,
/// and returns where it ends. Between the items of a structured
/// reference, `Table1[[#Headers],[Q1]]`, the list separator is the
/// language's; anything else in brackets is a name and stays as it is.
fn convert_brackets(src: &str, start: usize, from: char, to: char, out: &mut String) -> usize {
    let mut depth = 0;
    let mut escaped = false;
    let mut after_item = false;
    for (k, ch) in src[start..].char_indices() {
        let end = start + k + ch.len_utf8();
        if escaped {
            escaped = false;
            out.push(ch);
            continue;
        }
        match ch {
            '\'' => escaped = true,
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    out.push(ch);
                    return end;
                }
                if depth == 1 {
                    after_item = true;
                    out.push(ch);
                    continue;
                }
            }
            _ if depth == 1 && after_item && ch == from => {
                out.push(to);
                after_item = false;
                continue;
            }
            _ if ch.is_whitespace() => {
                out.push(ch);
                continue;
            }
            _ => {}
        }
        if depth == 1 {
            after_item = false;
        }
        out.push(ch);
    }
    src.len()
}

#[cfg(test)]
#[path = "locale_tests.rs"]
mod tests;
