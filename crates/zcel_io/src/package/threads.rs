//! Writing threaded comments. The writer has no threaded comments, so a
//! save writes a thread's legacy placeholder note through it, as Excel
//! pairs every thread with one for versions that cannot read threads, and
//! adds the threaded comments parts and the workbook's list of persons to
//! the package it built. Each comment keeps its id, person, mentions and
//! the parts zcel does not model.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Cursor;

use zcel_core::{
    Book, CellRef, CommentMeta, Mention, NO_PROVIDER, Note, NoteBox, Person, new_comment_id,
};
use zip::ZipArchive;

use super::{
    CONTENT_TYPES, Doc, Rels, Tag, Types, WORKBOOK, WORKBOOK_RELS, children, escape, local,
    malformed, parse_part, rels_part, required, rewrite_zip, sheet_entries, split_element, text,
    zip_error,
};
use crate::Error;

pub(crate) const THREADED_REL: &str =
    "http://schemas.microsoft.com/office/2017/10/relationships/threadedComment";
pub(crate) const PERSON_REL: &str =
    "http://schemas.microsoft.com/office/2017/10/relationships/person";
const THREADED_TYPE: &str = "application/vnd.ms-excel.threadedcomments+xml";
const PERSON_TYPE: &str = "application/vnd.ms-excel.person+xml";
const THREADED_NS: &str = "http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments";
const MAIN_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const MC_NS: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const XR_NS: &str = "http://schemas.microsoft.com/office/spreadsheetml/2014/revision";
/// Where the persons part goes, as Excel puts it.
pub(crate) const PERSONS_PART: &str = "xl/persons/person.xml";

/// What Excel writes in the legacy note it pairs with a thread, before
/// the thread's comments.
const PLACEHOLDER: &str = "[Threaded comment]\n\nYour version of Excel allows you to read this threaded comment; however, any edits to it will get removed if the file is opened in a newer version of Excel. Learn more: https://go.microsoft.com/fwlink/?linkid=870924\n\nComment:\n    ";

/// One comment as written: the first of a thread or a reply.
struct Comment {
    id: String,
    person_id: String,
    date: Option<String>,
    text: String,
    /// The comment's mentions, then the elements zcel does not model, as
    /// the file had them.
    kept: String,
}

/// A thread as written.
pub(crate) struct Thread {
    at: CellRef,
    done: bool,
    /// The first comment, then the replies.
    comments: Vec<Comment>,
}

impl Thread {
    /// The thread's id: its first comment's.
    pub(crate) fn id(&self) -> &str {
        &self.comments[0].id
    }

    pub(crate) fn at(&self) -> CellRef {
        self.at
    }

    /// The text of the legacy note Excel pairs with the thread.
    pub(crate) fn placeholder(&self) -> String {
        let mut out = PLACEHOLDER.to_owned();
        for (i, c) in self.comments.iter().enumerate() {
            if i > 0 {
                out.push_str("\nReply:\n    ");
            }
            out.push_str(&c.text);
        }
        out
    }
}

/// Every sheet's threads, in tab order, and the persons they are by.
pub(crate) struct Plan {
    pub(crate) sheets: Vec<Vec<Thread>>,
    /// Each sheet's notes whose text is as the file had it, with the runs
    /// the file had it in, to put back in place of the writer's.
    runs: Vec<HashMap<CellRef, String>>,
    /// Each sheet's notes (and threads' placeholders) whose boxes the
    /// file placed, to anchor the writer's note shapes where it had them.
    boxes: Vec<HashMap<CellRef, NoteBox>>,
    persons: Vec<Person>,
}

impl Plan {
    /// The threads of the book, with ids made up for comments that have
    /// none and persons for authors the book does not list. The sheets
    /// `keep[i]` marks keep the file's threads, so none are planned there.
    pub(crate) fn new(book: &Book, keep: &[bool]) -> Self {
        let mut persons: Vec<Person> = book.persons().to_vec();
        let mut person_of = |author: Option<&str>, meta: &CommentMeta| -> String {
            if let Some(id) = &meta.person_id
                && persons.iter().any(|p| &p.id == id)
            {
                return id.clone();
            }
            let name = author.unwrap_or_default();
            if let Some(p) = persons.iter().find(|p| {
                p.display_name == name
                    && p.provider_id
                        .as_deref()
                        .is_none_or(|provider| provider == NO_PROVIDER)
            }) {
                return p.id.clone();
            }
            let id = meta.person_id.clone().unwrap_or_else(new_comment_id);
            persons.push(Person {
                id: id.clone(),
                display_name: name.to_owned(),
                user_id: Some(name.to_owned()),
                provider_id: Some(NO_PROVIDER.to_owned()),
                kept: String::new(),
            });
            id
        };
        let mut used: HashSet<String> = HashSet::new();
        let mut fresh_id = |meta: &CommentMeta| match &meta.id {
            Some(id) if used.insert(id.clone()) => id.clone(),
            _ => {
                let id = new_comment_id();
                used.insert(id.clone());
                id
            }
        };
        let mut sheets = Vec::new();
        let mut runs = Vec::new();
        let mut boxes = Vec::new();
        for (index, sheet) in book.sheet_ids().into_iter().enumerate() {
            let mut threads = Vec::new();
            let mut kept_runs = HashMap::new();
            let mut placed = HashMap::new();
            let skip = keep.get(index).copied().unwrap_or(false);
            for (&at, note) in book.notes(sheet).filter(|_| !skip).into_iter().flatten() {
                if let Some(shape) = note.shape {
                    placed.insert(at, shape);
                }
                if !note.threaded {
                    if !note.meta.kept.is_empty() && note.text == note.meta.kept_text {
                        kept_runs.insert(at, note.meta.kept.clone());
                    }
                    continue;
                }
                let mut comments = vec![Comment {
                    id: fresh_id(&note.meta),
                    person_id: person_of(note.author.as_deref(), &note.meta),
                    date: note.date.clone(),
                    text: note.text.clone(),
                    kept: extras(&note.meta),
                }];
                for reply in &note.replies {
                    comments.push(Comment {
                        id: fresh_id(&reply.meta),
                        person_id: person_of(reply.author.as_deref(), &reply.meta),
                        date: reply.date.clone(),
                        text: reply.text.clone(),
                        kept: extras(&reply.meta),
                    });
                }
                threads.push(Thread {
                    at,
                    done: note.done,
                    comments,
                });
            }
            sheets.push(threads);
            runs.push(kept_runs);
            boxes.push(placed);
        }
        Self {
            sheets,
            runs,
            boxes,
            persons,
        }
    }

    fn has_threads(&self) -> bool {
        self.sheets.iter().any(|t| !t.is_empty())
    }

    fn is_empty(&self) -> bool {
        !self.has_threads()
            && self.runs.iter().all(HashMap::is_empty)
            && self.boxes.iter().all(HashMap::is_empty)
    }
}

/// What a comment has after its text: its mentions, as Excel writes
/// them, and the elements zcel does not model.
fn extras(meta: &CommentMeta) -> String {
    let mut out = String::new();
    if !meta.mentions.is_empty() {
        out.push_str("<mentions>");
        for m in &meta.mentions {
            let mut tag = Tag {
                name: "mention".to_owned(),
                attrs: Vec::new(),
            };
            tag.set("mentionpersonId", escape(&m.person_id));
            tag.set("mentionId", escape(&m.id));
            tag.set("startIndex", m.start.to_string());
            tag.set("length", m.len.to_string());
            out.push_str(&tag.to_xml(""));
        }
        out.push_str("</mentions>");
    }
    for c in children(&format!("<k>{}</k>", meta.kept)) {
        if local(&c.name) != "mentions" {
            out.push_str(&c.xml);
        }
    }
    out
}

/// The mentions of a `<mentions>` element.
fn read_mentions(xml: &str) -> Vec<Mention> {
    children(xml)
        .into_iter()
        .filter(|m| local(&m.name) == "mention")
        .filter_map(|m| {
            let tag = Tag::parse(&m.xml)?;
            Some(Mention {
                person_id: tag.get("mentionpersonId")?,
                id: tag.get("mentionId").unwrap_or_else(new_comment_id),
                start: tag.get("startIndex")?.parse().ok()?,
                len: tag.get("length")?.parse().ok()?,
            })
        })
        .collect()
}

/// A threaded comments part for `threads`.
fn threads_xml(threads: &[Thread]) -> String {
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <ThreadedComments xmlns=\"{THREADED_NS}\" xmlns:x=\"{MAIN_NS}\">"
    );
    for thread in threads {
        let root = thread.id().to_owned();
        for (i, c) in thread.comments.iter().enumerate() {
            let mut tag = Tag {
                name: "threadedComment".to_owned(),
                attrs: Vec::new(),
            };
            tag.set("ref", thread.at.to_string());
            if let Some(date) = &c.date {
                tag.set("dT", escape(date));
            }
            tag.set("personId", escape(&c.person_id));
            tag.set("id", escape(&c.id));
            if i > 0 {
                tag.set("parentId", escape(&root));
            } else if thread.done {
                tag.set("done", "1");
            }
            let inner = format!("<text>{}</text>{}", escape(&c.text), c.kept);
            out.push_str(&tag.to_xml(&inner));
        }
    }
    out.push_str("</ThreadedComments>");
    out
}

/// The persons part.
fn persons_xml(persons: &[Person]) -> String {
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <personList xmlns=\"{THREADED_NS}\" xmlns:x=\"{MAIN_NS}\">"
    );
    for p in persons {
        let mut tag = Tag {
            name: "person".to_owned(),
            attrs: Vec::new(),
        };
        tag.set("displayName", escape(&p.display_name));
        tag.set("id", escape(&p.id));
        if let Some(user) = &p.user_id {
            tag.set("userId", escape(user));
        }
        if let Some(provider) = &p.provider_id {
            tag.set("providerId", escape(provider));
        }
        out.push_str(&tag.to_xml(&p.kept));
    }
    out.push_str("</personList>");
    out
}

/// A legacy comments part with each thread's placeholder marked with the
/// thread's id, as Excel marks it, and the notes of `runs` in the runs
/// the file had them in.
fn mark_placeholders(
    xml: &str,
    ids: &HashMap<CellRef, String>,
    runs: &HashMap<CellRef, String>,
) -> Option<String> {
    let doc = Doc::parse(xml)?;
    let mut root = doc.root.clone();
    if !ids.is_empty() && !root.attrs.iter().any(|(k, _)| k == "xmlns:xr") {
        root.set("xmlns:mc", MC_NS);
        let ignorable = match root.get("mc:Ignorable") {
            Some(v) if !v.split_whitespace().any(|p| p == "xr") => format!("{v} xr"),
            Some(v) => v,
            None => "xr".to_owned(),
        };
        root.set("mc:Ignorable", ignorable);
        root.set("xmlns:xr", XR_NS);
    }
    let mut body = String::new();
    for child in &doc.children {
        if local(&child.name) != "commentList" {
            body.push_str(&child.xml);
            continue;
        }
        let (list, _) = split_element(&child.xml)?;
        let mut comments = String::new();
        for comment in children(&child.xml) {
            let (mut tag, inner) = split_element(&comment.xml)?;
            let at = tag.get("ref").and_then(|r| r.parse::<CellRef>().ok());
            if let Some(id) = at.and_then(|at| ids.get(&at)) {
                tag.set("xr:uid", escape(id));
            }
            let kept = at.and_then(|at| runs.get(&at)).map(|runs| {
                children(&comment.xml)
                    .into_iter()
                    .map(|c| match split_element(&c.xml) {
                        Some((text, _)) if local(&c.name) == "text" => text.to_xml(runs),
                        _ => c.xml,
                    })
                    .collect::<String>()
            });
            comments.push_str(&tag.to_xml(kept.as_deref().unwrap_or(inner)));
        }
        body.push_str(&list.to_xml(&comments));
    }
    Some(format!("{}{}", doc.prolog, root.to_xml(&body)))
}

/// The generated package with the threads of `plan` written in: a
/// threaded comments part for each sheet with threads, beside the legacy
/// comments the writer made with their placeholders, and the persons.
/// Notes whose text is as the file had it get back the runs it had them
/// in: the author line Excel puts on a note made in its window, or none
/// for one made otherwise, and the note's fonts.
pub(crate) fn with_threads(generated: Vec<u8>, plan: &Plan) -> Result<Vec<u8>, Error> {
    if plan.is_empty() {
        return Ok(generated);
    }
    let mut zip = ZipArchive::new(Cursor::new(generated.as_slice())).map_err(zip_error)?;
    let workbook = parse_part(&mut zip, WORKBOOK)?;
    let mut rels =
        Rels::parse(&required(&mut zip, WORKBOOK_RELS)?).ok_or_else(|| malformed(WORKBOOK_RELS))?;
    let mut types = Types::parse(&required(&mut zip, CONTENT_TYPES)?)
        .ok_or_else(|| malformed(CONTENT_TYPES))?;
    let mut replaced: HashMap<String, Vec<u8>> = HashMap::new();
    let mut added: Vec<(String, Vec<u8>)> = Vec::new();
    let mut count = 0;
    for (((sheet, threads), runs), boxes) in sheet_entries(&workbook, &rels)
        .iter()
        .zip(&plan.sheets)
        .zip(&plan.runs)
        .zip(&plan.boxes)
    {
        if threads.is_empty() && runs.is_empty() && boxes.is_empty() {
            continue;
        }
        let rels_name = rels_part(&sheet.part);
        let mut sheet_rels = text(&mut zip, &rels_name)
            .and_then(|xml| Rels::parse(&xml))
            .ok_or_else(|| malformed(&rels_name))?;
        // The writer put every note's box beside its cell; those the file
        // placed go back where it had them.
        if !boxes.is_empty()
            && let Some(rel) = sheet_rels
                .all()
                .into_iter()
                .find(|r| r.kind.ends_with("/vmlDrawing"))
        {
            let part = rel.part("xl/worksheets");
            let xml = required(&mut zip, &part)?;
            let placed = super::vml::place_notes(&xml, boxes).ok_or_else(|| malformed(&part))?;
            replaced.insert(part, placed.into_bytes());
        }
        // The writer put the placeholders in the sheet's comments part.
        let ids: HashMap<CellRef, String> =
            threads.iter().map(|t| (t.at, t.id().to_owned())).collect();
        if let Some(rel) = sheet_rels
            .all()
            .into_iter()
            .find(|r| r.kind.ends_with("/comments"))
        {
            let part = rel.part("xl/worksheets");
            let xml = required(&mut zip, &part)?;
            let marked = mark_placeholders(&xml, &ids, runs).ok_or_else(|| malformed(&part))?;
            replaced.insert(part, marked.into_bytes());
        }
        if threads.is_empty() {
            continue;
        }
        count += 1;
        let part = format!("xl/threadedComments/threadedComment{count}.xml");
        let id = sheet_rels.fresh_id();
        sheet_rels.add(
            &id,
            THREADED_REL,
            &format!("../threadedComments/threadedComment{count}.xml"),
        );
        types.add_override(&part, THREADED_TYPE);
        added.push((part, threads_xml(threads).into_bytes()));
        replaced.insert(rels_name, sheet_rels.to_xml().into_bytes());
    }
    if plan.has_threads() {
        if !plan.persons.is_empty() {
            let id = rels.fresh_id();
            rels.add(&id, PERSON_REL, "persons/person.xml");
            types.add_override(PERSONS_PART, PERSON_TYPE);
            added.push((
                PERSONS_PART.to_owned(),
                persons_xml(&plan.persons).into_bytes(),
            ));
        }
        replaced.insert(WORKBOOK_RELS.to_owned(), rels.to_xml().into_bytes());
        replaced.insert(CONTENT_TYPES.to_owned(), types.to_xml().into_bytes());
    }
    rewrite_zip(&mut zip, replaced, &HashSet::new(), added)
}

/// The persons the package lists, as the book keeps them. Empty if it
/// lists none.
pub(crate) fn read_persons<S: AsRef<str>>(xmls: impl IntoIterator<Item = S>) -> Vec<Person> {
    xmls.into_iter()
        .flat_map(|xml| children(xml.as_ref()))
        .filter(|p| local(&p.name) == "person")
        .filter_map(|p| {
            let (tag, inner) = split_element(&p.xml)?;
            Some(Person {
                id: tag.get("id")?,
                display_name: tag.get("displayName").unwrap_or_default(),
                user_id: tag.get("userId"),
                provider_id: tag.get("providerId"),
                kept: inner.to_owned(),
            })
        })
        .collect()
}

/// A sheet's threads from its threaded comments part: each conversation's
/// first comment with its replies in order, the authors' names looked up
/// in `persons`.
pub(crate) fn read_threads(xml: &str, persons: &[Person]) -> Vec<(CellRef, Note)> {
    struct Read {
        parent: Option<String>,
        at: Option<CellRef>,
        done: bool,
        author: Option<String>,
        date: Option<String>,
        text: String,
        meta: CommentMeta,
    }
    let Some(doc) = Doc::parse(xml) else {
        return Vec::new();
    };
    let name_of = |id: &str| {
        persons
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.display_name.clone())
            .or_else(|| (id == super::privacy::NOBODY).then(|| zcel_core::NO_ONE.to_owned()))
    };
    let comments: Vec<Read> = doc
        .children_named("threadedComment")
        .filter_map(|c| {
            let (tag, _) = split_element(&c.xml)?;
            let parts = children(&c.xml);
            let text = parts
                .iter()
                .find(|t| local(&t.name) == "text")
                .map(|t| super::inner_text(&t.xml).replace("\r\n", "\n"))
                .unwrap_or_default();
            let kept: String = parts
                .iter()
                .filter(|t| !matches!(local(&t.name), "text" | "mentions"))
                .map(|t| t.xml.as_str())
                .collect();
            let mentions = parts
                .iter()
                .filter(|t| local(&t.name) == "mentions")
                .flat_map(|t| read_mentions(&t.xml))
                .collect();
            let person = tag.get("personId");
            Some(Read {
                parent: tag.get("parentId"),
                at: tag.get("ref").and_then(|r| r.parse().ok()),
                done: tag.get("done").is_some_and(|v| v == "1" || v == "true"),
                author: person.as_deref().and_then(name_of),
                date: tag.get("dT"),
                meta: CommentMeta {
                    id: tag.get("id"),
                    person_id: person,
                    kept,
                    kept_text: text.clone(),
                    mentions,
                },
                text,
            })
        })
        .collect();
    let mut out: BTreeMap<CellRef, Note> = BTreeMap::new();
    for root in comments.iter().filter(|c| c.parent.is_none()) {
        let Some(at) = root.at else {
            continue;
        };
        let mut replies: Vec<&Read> = comments
            .iter()
            .filter(|c| c.parent.is_some() && c.parent == root.meta.id)
            .collect();
        replies.sort_by(|a, b| a.date.cmp(&b.date));
        out.entry(at).or_insert_with(|| Note {
            author: root.author.clone(),
            text: root.text.clone(),
            replies: replies
                .into_iter()
                .map(|r| zcel_core::Reply {
                    author: r.author.clone(),
                    text: r.text.clone(),
                    date: r.date.clone(),
                    meta: r.meta.clone(),
                })
                .collect(),
            threaded: true,
            date: root.date.clone(),
            done: root.done,
            meta: root.meta.clone(),
            shape: None,
        });
    }
    out.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mentions_are_written_before_what_is_kept() {
        let meta = CommentMeta {
            kept: r#"<extLst><ext uri="{X}"/></extLst>"#.to_owned(),
            mentions: vec![Mention {
                person_id: "{P}".into(),
                id: "{M}".into(),
                start: 0,
                len: 4,
            }],
            ..CommentMeta::default()
        };
        let written = extras(&meta);
        assert_eq!(
            written,
            r#"<mentions><mention mentionpersonId="{P}" mentionId="{M}" startIndex="0" length="4"/></mentions><extLst><ext uri="{X}"/></extLst>"#
        );
        let parts = children(&format!("<k>{written}</k>"));
        assert_eq!(read_mentions(&parts[0].xml), meta.mentions);
    }

    #[test]
    fn placeholders_get_the_thread_id() {
        let xml = r#"<?xml version="1.0"?>
<comments xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><authors><author>tc={T}</author></authors><commentList><comment ref="B2" authorId="0"><text><t>x</t></text></comment><comment ref="C3" authorId="0"><text><t>y</t></text></comment></commentList></comments>"#;
        let ids = HashMap::from([("B2".parse().unwrap(), "{T}".to_owned())]);
        let marked = mark_placeholders(xml, &ids, &HashMap::new()).unwrap();
        assert!(marked.contains(r#"<comment ref="B2" authorId="0" xr:uid="{T}">"#));
        assert!(marked.contains(r#"<comment ref="C3" authorId="0">"#));
        assert!(marked.contains(r#"mc:Ignorable="xr""#));
        assert!(marked.starts_with("<?xml"));
    }
}
