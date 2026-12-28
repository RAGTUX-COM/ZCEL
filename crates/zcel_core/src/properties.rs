//! A workbook's document properties: what File > Info shows and edits
//! (title, tags, author and the rest), and what is only shown there (who
//! saved it last and when).

/// The properties of a workbook. An empty text is a property not set.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DocProperties {
    pub title: String,
    pub subject: String,
    /// The authors, split by `;`.
    pub author: String,
    /// Tags, split by `;`: `keywords` in the file.
    pub tags: String,
    pub comments: String,
    pub category: String,
    pub status: String,
    pub manager: String,
    pub company: String,
    /// What relative links are relative to.
    pub hyperlink_base: String,
    /// Who saved the workbook last.
    pub last_modified_by: String,
    /// When it was made, last saved and last printed: ISO 8601 in UTC, as
    /// the file has them, or empty.
    pub created: String,
    pub modified: String,
    pub printed: String,
    /// The workbook is marked as final (Info > Protect Workbook): it
    /// opens to be read, until someone chooses to edit it anyway.
    pub is_final: bool,
    /// How many properties the file has of its makers' own (Advanced
    /// Properties > Custom). zcel does not show them; a save keeps them,
    /// unless this is made 0.
    pub custom: usize,
    /// A save takes out the names of people (`filterPrivacy` in the file):
    /// Inspect Document's Remove All sets it, and the file keeps it.
    pub remove_personal: bool,
    /// A save leaves out the custom XML data the file has. No file says
    /// so: once saved, there is none.
    pub drop_custom_xml: bool,
}

/// A property a person can edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DocProperty {
    Title,
    Tags,
    Comments,
    Status,
    Categories,
    Subject,
    HyperlinkBase,
    Company,
    Manager,
    Author,
}

impl DocProperty {
    /// Excel's name for it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Title => "Title",
            Self::Tags => "Tags",
            Self::Comments => "Comments",
            Self::Status => "Status",
            Self::Categories => "Categories",
            Self::Subject => "Subject",
            Self::HyperlinkBase => "Hyperlink Base",
            Self::Company => "Company",
            Self::Manager => "Manager",
            Self::Author => "Author",
        }
    }

    /// What its empty field says.
    pub fn hint(self) -> &'static str {
        match self {
            Self::Title => "Add a title",
            Self::Tags => "Add a tag",
            Self::Comments => "Add comments",
            Self::Status => "Add text",
            Self::Categories => "Add a category",
            Self::Subject => "Specify the subject",
            Self::HyperlinkBase => "Add text",
            Self::Company => "Specify the company",
            Self::Manager => "Specify the manager",
            Self::Author => "Add an author",
        }
    }
}

impl DocProperties {
    pub fn get(&self, property: DocProperty) -> &str {
        match property {
            DocProperty::Title => &self.title,
            DocProperty::Tags => &self.tags,
            DocProperty::Comments => &self.comments,
            DocProperty::Status => &self.status,
            DocProperty::Categories => &self.category,
            DocProperty::Subject => &self.subject,
            DocProperty::HyperlinkBase => &self.hyperlink_base,
            DocProperty::Company => &self.company,
            DocProperty::Manager => &self.manager,
            DocProperty::Author => &self.author,
        }
    }

    pub fn set(&mut self, property: DocProperty, text: &str) {
        let field = match property {
            DocProperty::Title => &mut self.title,
            DocProperty::Tags => &mut self.tags,
            DocProperty::Comments => &mut self.comments,
            DocProperty::Status => &mut self.status,
            DocProperty::Categories => &mut self.category,
            DocProperty::Subject => &mut self.subject,
            DocProperty::HyperlinkBase => &mut self.hyperlink_base,
            DocProperty::Company => &mut self.company,
            DocProperty::Manager => &mut self.manager,
            DocProperty::Author => &mut self.author,
        };
        text.clone_into(field);
    }
}

impl crate::Book {
    /// The book's document properties.
    pub fn properties(&self) -> &DocProperties {
        &self.properties
    }

    /// Replaces the document properties, returning those it had.
    pub fn set_properties(&mut self, properties: DocProperties) -> DocProperties {
        std::mem::replace(&mut self.properties, properties)
    }

    /// Whether the file the book was read from carries digital signatures
    /// that nobody has let go of yet. They are over the bytes of the file,
    /// so that a file written from the book has none; until someone agrees
    /// to that the book is one to read. No step undoes it.
    pub fn is_signed(&self) -> bool {
        self.is_signed
    }

    pub fn set_signed(&mut self, is_signed: bool) {
        self.is_signed = is_signed;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_property_is_its_own() {
        const ALL: [DocProperty; 10] = [
            DocProperty::Title,
            DocProperty::Tags,
            DocProperty::Comments,
            DocProperty::Status,
            DocProperty::Categories,
            DocProperty::Subject,
            DocProperty::HyperlinkBase,
            DocProperty::Company,
            DocProperty::Manager,
            DocProperty::Author,
        ];
        let mut p = DocProperties::default();
        for property in ALL {
            p.set(property, property.label());
        }
        for property in ALL {
            assert_eq!(p.get(property), property.label());
        }
    }
}
