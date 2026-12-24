use super::*;
use crate::SheetId;
use crate::formula::{function_names, parse_with};
use std::collections::HashMap;

use FormulaLocale::*;

/// Invariant formulas (after the `=`) that every locale must carry there
/// and back unchanged.
const FORMULAS: &[&str] = &[
    "SUM(1.5,A1)",
    "SUM(A1:B3,Sheet2!C1,'My, Sheet; 2'!D4:D9)",
    "IF(AND(A1>0.5,B1<>\"\"),VLOOKUP(A1,Sheet2!A:B,2,FALSE),SUMPRODUCT((A1:A3>1)*B1:B3))",
    "IF(A1=\"a,b;c.d\\e\",1.5,\"x.y,z\")",
    "1.5E-3+2E+10*.5-3.25e2",
    "{1,2;3,4}",
    "{1.5,-2.25;3,4E-2}",
    "SUM({1,2,3}*{4;5;6})",
    "{TRUE,\"a,b;c\";#N/A,FALSE}",
    "INDEX({\"x\",\"y\"},1,2)",
    "IF(ISERROR(A1),#N/A,#VALUE!)&#REF!&#NAME?&#NUM!&#DIV/0!&#NULL!",
    "IFERROR(1/0,#SPILL!)",
    "COUNTIF(A:A,\">0.5\")+COUNTIFS(A1:A9,\"<>,\",B1:B9,\";\")",
    "SUM(Table1[Q1],Table1[[#Headers],[Q1]],Table1[[#Data],[Q,1]:[Q;2]])",
    "Table1[@Amount]*Table1[[#This Row],[Rate]]",
    "SUM(Sales[[#All],[Jan]:[Mar]])",
    "LET(x,1.5,y,{1,2},x*SUM(y))",
    "LAMBDA(a,[b],a+IF(ISOMITTED(b),0,b))(1,2)",
    "MyName+SUM(Rate,2)*SUMME",
    "SUM(Sheet1:Sheet3!A1)",
    "[1]Sheet1!A1+SUM([2]Data!B1:B4)",
    "SORT(A1#,1,-1)+@B1:B5+10%",
    "SUM((A1,B1),C1:D2 C2:D3)",
    "TEXTJOIN(\", \",TRUE,A1:A3)",
    "ROUND(PI()*2.5,2)&TEXT(TODAY(),\"dd.mm.yyyy\")",
    "XLOOKUP(1.5,A1:A9,B1:B9,\"none\",0,1)",
    "IF(TRUE,FALSE(),TRUE())",
    "_xlfn.SINGLE(A1)+STDEV.S(A1:A9)+NORM.S.DIST(0.5,TRUE)",
    "OFFSET(A1,1,2)+DATEVALUE(\"2024-01-01\")",
    "SUMIFS(C:C,A:A,\"x\",B:B,\">=1.5\")",
];

#[test]
fn every_formula_parses_in_its_invariant_form() {
    for f in FORMULAS {
        if f.contains('[') && f.contains('!') {
            continue; // other workbooks need a lookup
        }
        let parsed = parse_with(f, &|_| Some(SheetId(1)));
        assert!(parsed.is_ok(), "{f}: {parsed:?}");
    }
}

#[test]
fn every_locale_round_trips_every_formula() {
    for locale in FormulaLocale::ALL {
        for f in FORMULAS {
            let local = locale.localize(f);
            assert_eq!(locale.delocalize(&local), *f, "{locale:?}: {f} -> {local}");
            // And back: what is shown is what was typed.
            let again = locale.delocalize(&local);
            assert_eq!(locale.localize(&again), local, "{locale:?}: {local}");
        }
    }
}

#[test]
fn every_function_name_round_trips() {
    for locale in FormulaLocale::ALL {
        for name in function_names() {
            let f = format!("{name}(1.5,A1)");
            let local = locale.localize(&f);
            assert_eq!(locale.delocalize(&local), f, "{locale:?}: {local}");
        }
        let names = locale.function_names();
        assert_eq!(names.len(), function_names().len());
        assert!(names.windows(2).all(|w| w[0] < w[1]), "{locale:?} names");
    }
}

/// `s` in lower case as the language writes it: Turkish lowers `I` to
/// `ı` and `İ` to `i`.
fn lower(locale: FormulaLocale, s: &str) -> String {
    match locale {
        TrTr => s.replace('I', "ı").replace('İ', "i").to_lowercase(),
        _ => s.to_lowercase(),
    }
}

#[test]
fn every_function_name_is_taken_in_lower_case() {
    for locale in FormulaLocale::ALL {
        for name in function_names() {
            let f = format!("{name}(1.5,A1)");
            let typed = lower(locale, &locale.localize(&f));
            let taken = locale.delocalize(&typed);
            assert_eq!(taken.to_uppercase(), f, "{locale:?}: {typed}");
        }
    }
}

#[test]
fn no_two_functions_share_a_name_in_any_language() {
    for locale in FormulaLocale::ALL {
        let mut seen: HashMap<String, &str> = HashMap::new();
        for &name in function_names() {
            let local = locale.function_name(name);
            // Nor does a localised name read as another function's English
            // name, case and Turkish's dotted I aside.
            let key = FormulaLocale::fold_name(local);
            if let Some(other) = seen.insert(key.clone(), name) {
                panic!("{locale:?}: {name} and {other} are both {local}");
            }
            if key != name && function_names().contains(&key.as_str()) {
                assert_ne!(
                    locale.function_name(&key),
                    key,
                    "{locale:?}: {name} is {local}, which {key} keeps"
                );
            }
        }
    }
}

fn check(locale: FormulaLocale, invariant: &str, local: &str) {
    assert_eq!(locale.localize(invariant), local, "{locale:?} localize");
    assert_eq!(locale.delocalize(local), invariant, "{locale:?} delocalize");
}

#[test]
fn german() {
    check(
        DeDe,
        "FORECAST.ETS(A1,B1:B9,C1:C9,4)",
        "PROGNOSE.ETS(A1;B1:B9;C1:C9;4)",
    );
    check(
        DeDe,
        "FORECAST.ETS.SEASONALITY(B1:B9,C1:C9)",
        "PROGNOSE.ETS.SAISONALITÄT(B1:B9;C1:C9)",
    );
    check(DeDe, "SUM(1.5,A1)", "SUMME(1,5;A1)");
    check(DeDe, "{1,2;3,4}", "{1.2;3.4}");
    check(DeDe, "{1.5,2.5;-3,4}", "{1,5.2,5;-3.4}");
    check(DeDe, "{TRUE,FALSE}", "{WAHR.FALSCH}");
    check(DeDe, "1.5E-3", "1,5E-3");
    check(
        DeDe,
        "IF(ISERROR(A1),#N/A,#VALUE!)",
        "WENN(ISTFEHLER(A1);#NV;#WERT!)",
    );
    check(
        DeDe,
        "VLOOKUP(A1,Sheet2!A:B,2,FALSE)",
        "SVERWEIS(A1;Sheet2!A:B;2;FALSCH)",
    );
    check(DeDe, "COUNTIF(A:A,\">0,5\")", "ZÄHLENWENN(A:A;\">0,5\")");
    check(DeDe, "OFFSET(A1,1,1)", "BEREICH.VERSCHIEBEN(A1;1;1)");
    check(
        DeDe,
        "SUM(Table1[[#Headers],[Q1]])",
        "SUMME(Table1[[#Headers];[Q1]])",
    );
    check(DeDe, "SUM((A1,B1))", "SUMME((A1;B1))");
    // A sheet or defined name that reads like a function stays.
    check(DeDe, "SUMME!A1+SUM!B1+WENN", "SUMME!A1+SUM!B1+WENN");
}

#[test]
fn french_spanish_italian_dutch_portuguese() {
    check(FrFr, "SUM(1.5,A1)", "SOMME(1,5;A1)");
    check(FrFr, "{1,2;3,4}", "{1.2;3.4}");
    check(FrFr, "IF(TRUE,#NUM!,#N/A)", "SI(VRAI;#NOMBRE!;#N/A)");
    check(FrFr, "COUNTIF(A1:A3,1)", "NB.SI(A1:A3;1)");
    check(EsEs, "SUM(1.5,A1)", "SUMA(1,5;A1)");
    check(EsEs, "{1,2;3,4}", "{1\\2;3\\4}");
    check(EsEs, "IF(FALSE,#NAME?,1)", "SI(FALSO;#¿NOMBRE?;1)");
    check(ItIt, "IF(TRUE,#N/A,0.5)", "SE(VERO;#N/D;0,5)");
    check(ItIt, "{1.5,2;3,4}", "{1,5\\2;3\\4}");
    check(NlNl, "IF(FALSE,#DIV/0!,1)", "ALS(ONWAAR;#DEEL/0!;1)");
    check(PtPt, "SUM(1.5,A1)", "SOMA(1,5;A1)");
    check(PtBr, "VLOOKUP(1,A1:B2,2,FALSE)", "PROCV(1;A1:B2;2;FALSO)");
}

#[test]
fn the_other_european_languages() {
    check(SvSe, "SUM(1.5,A1)", "SUMMA(1,5;A1)");
    check(
        SvSe,
        "IF(TRUE,VLOOKUP(1,A1:B2,2,FALSE))",
        "OM(SANT;LETARAD(1;A1:B2;2;FALSKT))",
    );
    check(DaDk, "IF(TRUE,SUM(A1),0.5)", "HVIS(SAND;SUM(A1);0,5)");
    check(NbNo, "IF(FALSE,SUM(A1))", "HVIS(USANN;SUMMER(A1))");
    check(FiFi, "IF(TRUE,SUM(1.5))", "JOS(TOSI;SUMMA(1,5))");
    check(PlPl, "IF(FALSE,SUM(1.5))", "JEŻELI(FAŁSZ;SUMA(1,5))");
    check(
        RuRu,
        "IF(TRUE,VLOOKUP(1,A1:B2,2,FALSE))",
        "ЕСЛИ(ИСТИНА;ВПР(1;A1:B2;2;ЛОЖЬ))",
    );
    check(RuRu, "{1,2;3,4}", "{1\\2;3\\4}");
    check(
        CsCz,
        "IF(TRUE,SUM(1.5),FALSE)",
        "KDYŽ(PRAVDA;SUMA(1,5);NEPRAVDA)",
    );
    check(HuHu, "IF(TRUE,SUM(1.5))", "HA(IGAZ;SZUM(1,5))");
    // Czech from all of Microsoft's Czech reference; SUMIF and INDEX keep
    // their English names there.
    check(
        CsCz,
        "OR(LEFT(A1)=\"a\",SUMIF(A:A,1)>INDEX(B:B,2))",
        "NEBO(ZLEVA(A1)=\"a\";SUMIF(A:A;1)>INDEX(B:B;2))",
    );
    // Microsoft's reference over LibreOffice's names where they differ.
    check(
        PlPl,
        "AND(COUNT(A1:A3),TRUE)",
        "ORAZ(ILE.LICZB(A1:A3);PRAWDA)",
    );
    check(RuRu, "LEFT(A1,2)&RIGHT(A1)", "ЛЕВСИМВ(A1;2)&ПРАВСИМВ(A1)");
    // Typed in any case, as Excel takes them.
    assert_eq!(RuRu.delocalize("сумм(1;2)"), "SUM(1,2)");
}

#[test]
fn turkish() {
    check(TrTr, "SUM(1.5,A1)", "TOPLA(1,5;A1)");
    check(
        TrTr,
        "IF(TRUE,VLOOKUP(1,A1:B2,2,FALSE))",
        "EĞER(DOĞRU;DÜŞEYARA(1;A1:B2;2;YANLIŞ))",
    );
    check(
        TrTr,
        "INDEX(A1:B2,1,2)&COUNTIF(A:A,\">0,5\")",
        "İNDİS(A1:B2;1;2)&EĞERSAY(A:A;\">0,5\")",
    );
    check(TrTr, "AND(TRUE,{1,2;3,4})", "VE(DOĞRU;{1;2\\3;4})");
    check(
        TrTr,
        "FVSCHEDULE(1,{0.09,0.11,0.1})",
        "GDPROGRAM(1;{0,09;0,11;0,1})",
    );
    // Some Turkish names have `_` in them.
    check(
        TrTr,
        "COUNT(A1:A3)+IRR(B1:B4)",
        "BAĞ_DEĞ_SAY(A1:A3)+İÇ_VERİM_ORANI(B1:B4)",
    );
    let src = "bağ_değ_say(A1;";
    let call = TrTr.call_context(src, src.len()).unwrap();
    assert_eq!((call.name.as_str(), call.arg), ("COUNT", 1));
    // Turkish capitals and small letters: `indis` and `İNDİS` alike, and
    // `yanlış` with its dotless ı.
    assert_eq!(TrTr.delocalize("indis(A1:B2;1)"), "INDEX(A1:B2,1)");
    assert_eq!(TrTr.delocalize("INDIS(A1:B2;1)"), "INDEX(A1:B2,1)");
    assert_eq!(TrTr.delocalize("eğer(yanlış;1)"), "IF(FALSE,1)");
    assert_eq!(TrTr.invariant_function_name("düşeyara"), Some("VLOOKUP"));
    assert_eq!(
        (
            TrTr.decimal_separator(),
            TrTr.list_separator(),
            TrTr.array_column_separator(),
            TrTr.array_row_separator()
        ),
        (',', ';', ';', '\\')
    );
}

#[test]
fn error_values_are_written_in_the_eight_newer_languages_as_microsoft_writes_them() {
    const ALL: &str = "#NULL!&#DIV/0!&#VALUE!&#REF!&#NAME?&#NUM!&#N/A&#GETTING_DATA&#SPILL!&#CALC!";
    let cases = [
        (
            SvSe,
            "#SKÄRNING!&#DIVISION/0!&#VÄRDEFEL!&#REFERENS!&#NAMN?&#OGILTIGT!&#SAKNAS!&#HÄMTAR_DATA&#SPILL!&#CALC!",
        ),
        (
            DaDk,
            "#NUL!&#DIVISION/0!&#VÆRDI!&#REFERENCE!&#NAVN?&#NUM!&#I/T&#HENTER_DATA&#OVERLØB!&#BEREGN!",
        ),
        (
            NbNo,
            "#NULL!&#DIV/0!&#VERDI!&#REF!&#NAVN?&#NUM!&#I/T&#HENTER_DATA&#OVERFLYT!&#BEREGN!",
        ),
        (
            FiFi,
            "#TYHJÄ!&#JAKO/0!&#ARVO!&#VIITTAUS!&#NIMI?&#LUKU!&#PUUTTUU!&#HAETAAN_TIETOJA&#LEVITTYMINEN!&#CALC!",
        ),
        (
            PlPl,
            "#ZERO!&#DZIEL/0!&#ARG!&#ADR!&#NAZWA?&#LICZBA!&#N/D!&#POBIERANIE_DANYCH&#ROZLANIE!&#OBL!",
        ),
        (
            RuRu,
            "#ПУСТО!&#ДЕЛ/0!&#ЗНАЧ!&#ССЫЛ!&#ИМЯ?&#ЧИСЛО!&#Н/Д&#ОЖИДАНИЕ_ДАННЫХ&#ПЕРЕНОС!&#CALC!",
        ),
        (
            CsCz,
            "#NULL!&#DIV/0!&#HODNOTA!&#ODKAZ!&#NÁZEV?&#ČÍSLO!&#NENÍ_K_DISPOZICI&#NAČÍTÁNÍ_DAT&#PRESAH!&#VÝPOČET!",
        ),
        (
            HuHu,
            "#NULLA!&#ZÉRÓOSZTÓ!&#ÉRTÉK!&#HIV!&#NÉV?&#SZÁM!&#HIÁNYZIK&#VÁRAKOZÁS_ADATRA&#SPILL!&#CALC!",
        ),
        (
            TrTr,
            "#BOŞ!&#SAYI/0!&#DEĞER!&#BAŞV!&#AD?&#SAYI!&#YOK&#VERİ_ALINIYOR&#TAŞMA!&#HESAPLA!",
        ),
    ];
    for (locale, local) in cases {
        check(locale, ALL, local);
        // Each one is what a cell shows, too.
        let shown: Vec<_> = CellError::ALL
            .into_iter()
            .filter(|e| ALL.split('&').any(|a| a == e.as_str()))
            .map(|e| (e.as_str(), locale.error_value(e)))
            .collect();
        for (en, local_one) in shown {
            assert_eq!(locale.localize(en), local_one, "{locale:?} {en}");
        }
        // Typed in English or in lower case, they are taken too.
        assert_eq!(locale.delocalize(ALL), ALL, "{locale:?}");
        let typed = locale.delocalize(&lower(locale, local)).to_uppercase();
        assert_eq!(typed, ALL, "{locale:?}");
    }
    // A Danish #NUL! is not the start of an English #NULL!.
    assert_eq!(
        DaDk.delocalize("HVIS(SAND;#NULL!;#NUL!)"),
        "IF(TRUE,#NULL!,#NULL!)"
    );
    assert_eq!(HuHu.delocalize("#NULL!+#NULLA!"), "#NULL!+#NULL!");
}

#[test]
fn spill_and_getting_data_are_written_in_the_first_languages_as_microsoft_writes_them() {
    const NEWER: &str = "#GETTING_DATA&#SPILL!&#CALC!";
    let cases = [
        (DeDe, "#DATEN_ABRUFEN&#ÜBERLAUF!&#CALC!"),
        (FrFr, "#CHARGEMENT_DONNEES&#PROPAGATION!&#CALC!"),
        (EsEs, "#OBTENIENDO_DATOS&#DESBORDAMIENTO!&#CALC!"),
        (ItIt, "#ESTRAZIONE_DATI_IN_CORSO&#ESPANSIONE!&#CALC!"),
        (NlNl, "#GEGEVENS_OPHALEN&#OVERLOPEN!&#BEREKENEN!"),
        (PtPt, "#OBTER_DADOS&#TRANSPOSIÇÃO!&#CALC!"),
        // Brazil's articles leave #GETTING_DATA in English.
        (PtBr, "#GETTING_DATA&#DESPEJAR!&#CALC!"),
    ];
    for (locale, local) in cases {
        check(locale, NEWER, local);
        assert_eq!(
            locale.delocalize(&lower(locale, local)).to_uppercase(),
            NEWER
        );
    }
    assert_eq!(DeDe.error_value(CellError::Spill), "#ÜBERLAUF!");
}

#[test]
fn cells_show_error_values_in_the_formula_language() {
    assert_eq!(DeDe.error_value(CellError::NA), "#NV");
    assert_eq!(SvSe.error_value(CellError::Div0), "#DIVISION/0!");
    assert_eq!(RuRu.error_value(CellError::Value), "#ЗНАЧ!");
    // Those a language writes as English does, and the ones no source
    // gives, stay English.
    assert_eq!(NbNo.error_value(CellError::Ref), "#REF!");
    assert_eq!(FiFi.error_value(CellError::Circular), "#CIRC!");
    assert_eq!(EnUs.error_value(CellError::NA), "#N/A");
    assert_eq!(JaJp.error_value(CellError::NA), "#N/A");
}

#[test]
fn validation_lists_are_split_by_the_list_separator() {
    assert_eq!(SvSe.localize_list("Ja,Nej, Kanske"), "Ja;Nej; Kanske");
    assert_eq!(SvSe.delocalize_list("Ja;Nej; Kanske"), "Ja,Nej, Kanske");
    assert_eq!(DeDe.delocalize_list("a,b;c"), "a,b,c");
    assert!(matches!(EnUs.localize_list("a,b"), Cow::Borrowed("a,b")));
    assert_eq!(JaJp.delocalize_list("a;b"), "a;b");
}

#[test]
fn separators_without_names() {
    // English-form languages change nothing.
    for locale in [EnUs, JaJp, ZhCn, KoKr] {
        assert!(locale.is_invariant());
        assert!(matches!(locale.localize("SUM(1.5,A1)"), Cow::Borrowed(_)));
    }
}

#[test]
fn typing_is_lenient() {
    // Any case, English names, and either array column separator.
    assert_eq!(DeDe.delocalize("summe(1;2)"), "SUM(1,2)");
    assert_eq!(DeDe.delocalize("zählenwenn(A:A;1)"), "COUNTIF(A:A,1)");
    assert_eq!(DeDe.delocalize("SUM(1,5;2)"), "SUM(1.5,2)");
    assert_eq!(DeDe.delocalize("{1\\2;3\\4}"), "{1,2;3,4}");
    assert_eq!(EsEs.delocalize("{1.2;3.4}"), "{1,2;3,4}");
    assert_eq!(DeDe.delocalize("WENN(wahr;#nv;#N/A)"), "IF(TRUE,#N/A,#N/A)");
    assert_eq!(DeDe.delocalize(",5+1,"), ".5+1.");
}

#[test]
fn unfinished_text_still_converts() {
    assert_eq!(DeDe.delocalize("SUMME(1,5;\"a;b"), "SUM(1.5,\"a;b");
    assert_eq!(DeDe.localize("SUM(1.5,'My sheet"), "SUMME(1,5;'My sheet");
    assert_eq!(
        DeDe.localize("SUM(T[[#Headers],[Q"),
        "SUMME(T[[#Headers];[Q"
    );
}

#[test]
fn inputs() {
    assert_eq!(DeDe.localize_input("=SUM(1.5,2)"), "=SUMME(1,5;2)");
    assert_eq!(DeDe.localize_input("{=SUM(1.5,2)}"), "{=SUMME(1,5;2)}");
    assert_eq!(DeDe.localize_input("1.5"), "1.5");
    assert_eq!(DeDe.localize_input("a,b"), "a,b");
    assert_eq!(DeDe.delocalize_input("=SUMME(1,5;2)"), "=SUM(1.5,2)");
    assert_eq!(DeDe.delocalize_input("SUMME(1,5;2)"), "SUMME(1,5;2)");
    assert_eq!(EnUs.delocalize_input("=SUM(1,2)"), "=SUM(1,2)");
}

#[test]
fn names_and_separators() {
    assert_eq!(DeDe.function_name("vlookup"), "SVERWEIS");
    assert_eq!(DeDe.function_name("NOSUCH"), "NOSUCH");
    assert_eq!(DeDe.invariant_function_name("sverweis"), Some("VLOOKUP"));
    assert_eq!(DeDe.invariant_function_name("SUM"), None);
    assert_eq!(EnUs.function_name("SUM"), "SUM");
    assert_eq!(
        (
            DeDe.decimal_separator(),
            DeDe.list_separator(),
            DeDe.array_column_separator(),
            DeDe.array_row_separator()
        ),
        (',', ';', '.', ';')
    );
    assert_eq!(EsEs.array_column_separator(), '\\');
    assert_eq!(EnUs.list_separator(), ',');
    assert!(DeDe.function_names().contains(&"SVERWEIS"));
    assert!(!DeDe.function_names().contains(&"VLOOKUP"));
    assert_eq!(EnUs.function_names(), function_names());
}

#[test]
fn tags() {
    assert_eq!(FormulaLocale::from_tag("de-DE"), Some(DeDe));
    assert_eq!(FormulaLocale::from_tag("de_AT.UTF-8"), Some(DeDe));
    assert_eq!(FormulaLocale::from_tag("pt_BR"), Some(PtBr));
    assert_eq!(FormulaLocale::from_tag("pt"), Some(PtPt));
    assert_eq!(FormulaLocale::from_tag("en-GB"), Some(EnUs));
    assert_eq!(FormulaLocale::from_tag("nn-NO"), Some(NbNo));
    assert_eq!(FormulaLocale::from_tag("tr_TR.UTF-8"), Some(TrTr));
    assert_eq!(FormulaLocale::from_tag("C"), None);
    assert_eq!(FormulaLocale::from_tag(""), None);
    for locale in FormulaLocale::ALL {
        assert_eq!(FormulaLocale::from_tag(locale.tag()), Some(locale));
    }
}

#[test]
fn editing_helpers_read_localised_text() {
    let src = "SUMME(A1;{1,5.2};Sheet2!B2:C3)";
    let spans: Vec<_> = DeDe
        .reference_spans(src)
        .into_iter()
        .map(|r| &src[r.span])
        .collect();
    assert_eq!(spans, ["A1", "Sheet2!B2:C3"]);
    // An array constant with `\` no longer cuts the references short.
    let src = "SUMA({1\\2};B1)";
    assert_eq!(EsEs.reference_spans(src).len(), 1);

    let call = DeDe.call_context("ZÄHLENWENN(A1:A3;", 18).unwrap();
    assert_eq!((call.name.as_str(), call.arg), ("COUNTIF", 1));
    let call = DeDe.call_context("summe({1.2};1,5;", 16).unwrap();
    assert_eq!((call.name.as_str(), call.arg), ("SUM", 2));

    let (text, caret) = DeDe.toggle_absolute("SUMME(1,5;A1)", 11).unwrap();
    assert_eq!((text.as_str(), caret), ("SUMME(1,5;$A$1)", 14));
    let (text, _) = DeDe.toggle_absolute("WENN(\"ä;ö\";A1;1,5)", 14).unwrap();
    assert_eq!(text, "WENN(\"ä;ö\";$A$1;1,5)");

    assert_eq!(DeDe.name_prefix_at("SUMME(1;sve", 11), Some(8..11));
}

/// Compares zcel with a localised Excel: `ZCEL_FORMULA_LOCAL` names the
/// file `tools/oracle/windows/formula-local.ps1` wrote there, each line an
/// invariant formula and how that Excel writes it. The locale is the one
/// for Excel's UI language, or `ZCEL_FORMULA_LOCALE` if set.
#[test]
#[ignore = "needs a file from a localised Excel"]
fn matches_a_localised_excel() {
    let path = std::env::var("ZCEL_FORMULA_LOCAL").expect("set ZCEL_FORMULA_LOCAL");
    let text = std::fs::read_to_string(&path).expect("read the file");
    let mut lines = text.lines();
    let header = lines.next().unwrap_or_default();
    let ui: u32 = header
        .split_whitespace()
        .find_map(|w| w.strip_prefix("ui="))
        .and_then(|n| n.parse().ok())
        .unwrap_or(1033);
    let locale = std::env::var("ZCEL_FORMULA_LOCALE")
        .ok()
        .and_then(|t| FormulaLocale::from_tag(&t))
        .or_else(|| FormulaLocale::ALL.into_iter().find(|l| lcid(*l) == ui))
        .unwrap_or_else(|| panic!("no formula locale for LCID {ui}"));
    let mut wrong = Vec::new();
    let mut count = 0;
    for line in lines {
        let Some((invariant, local)) = line.split_once('\t') else {
            continue;
        };
        count += 1;
        let shown = locale.localize_input(invariant);
        let taken = locale.delocalize_input(local);
        if shown != local || taken != invariant {
            wrong.push(format!(
                "{invariant}\n    Excel: {local}\n    zcel shows: {shown}\n    zcel takes Excel's as: {taken}"
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {count} formulas differ from Excel's in {}:\n{}",
        wrong.len(),
        locale.tag(),
        wrong.join("\n")
    );
}

/// Windows' language id for a locale, as Excel reports its UI language.
fn lcid(locale: FormulaLocale) -> u32 {
    match locale {
        EnUs => 1033,
        DeDe => 1031,
        FrFr => 1036,
        EsEs => 3082,
        ItIt => 1040,
        NlNl => 1043,
        PtPt => 2070,
        PtBr => 1046,
        SvSe => 1053,
        DaDk => 1030,
        NbNo => 1044,
        FiFi => 1035,
        PlPl => 1045,
        RuRu => 1049,
        CsCz => 1029,
        HuHu => 1038,
        TrTr => 1055,
        JaJp => 1041,
        ZhCn => 2052,
        KoKr => 1042,
    }
}
