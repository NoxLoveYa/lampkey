//! The pages of the project site. `site/template.html` holds all of them as sections of one
//! document; each address gets a file of its own from it, with its section shown and its own head,
//! so a direct visit, a shared link and a browser without JavaScript start on the right page.

use std::{error::Error, fs, path::Path};

type Res<T> = Result<T, Box<dyn Error>>;

/// The page served at the folder itself, as `index.html`.
const HOME: &str = "home";

#[derive(Debug, PartialEq)]
struct Page<'a> {
    id: &'a str,
    title: &'a str,
    description: &'a str,
}

/// Writes one HTML file per page of `site/template.html` into `site/` and returns their names.
pub fn write_pages(site: &Path) -> Res<Vec<String>> {
    let template = read_template(site)?;
    let mut written = Vec::new();
    for page in pages(&template)? {
        let file = file_name(page.id);
        fs::write(site.join(&file), render(&template, &page)?)?;
        written.push(file);
    }
    Ok(written)
}

/// The template with `{{effects}}` filled in, the number of effects the app has: page titles use it too.
fn read_template(site: &Path) -> Res<String> {
    Ok(fs::read_to_string(site.join("template.html"))?
        .replace("\r\n", "\n")
        .replace("{{effects}}", &crate::site_data::effect_count().to_string()))
}

fn file_name(id: &str) -> String {
    format!("{}.html", if id == HOME { "index" } else { id })
}

/// The value of `name="..."` in an opening tag.
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let start = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    tag[start..].split('"').next()
}

/// The pages of the template, in the order of the document. A page is a section with a
/// `data-title`; its opening tag stands on one line.
fn pages(template: &str) -> Res<Vec<Page<'_>>> {
    let mut list = Vec::new();
    for tag in template.lines().filter(|l| l.contains(" data-title=\"")) {
        let get = |name| attribute(tag, name).ok_or_else(|| format!("no {name} in {}", tag.trim()));
        let page = Page {
            id: get("id")?,
            title: get("data-title")?,
            description: get("data-description")?,
        };
        let plain = page.id.bytes().all(|b| b.is_ascii_lowercase());
        if page.id.is_empty() || !plain || !tag.trim_end().ends_with(" hidden>") {
            return Err(format!("not a hidden page with a plain id: {}", tag.trim()).into());
        }
        list.push(page);
    }
    if !list.iter().any(|p| p.id == HOME) {
        return Err("the template has no home page".into());
    }
    Ok(list)
}

fn render(template: &str, page: &Page) -> Res<String> {
    let file = if page.id == HOME {
        String::new()
    } else {
        file_name(page.id)
    };
    let own_section = format!(" id=\"{}\" data-title=\"", page.id);
    let own_link = format!(" data-nav=\"{}\"", page.id);
    let mut out = String::with_capacity(template.len());
    for line in template.lines() {
        let mut line = line.to_string();
        if let Some(only) = attribute(&line, "data-for") {
            if only != page.id {
                continue;
            }
            line = line.replace(&format!(" data-for=\"{}\"", page.id), "");
        }
        if line.contains(&own_section) {
            line = line.replace(" hidden>", ">");
        }
        line = line
            .replace(&own_link, &format!("{own_link} aria-current=\"page\""))
            .replace("{{page}}", page.id)
            .replace("{{file}}", &file)
            .replace("{{title}}", page.title)
            .replace("{{description}}", page.description);
        out.push_str(&line);
        out.push('\n');
    }
    match out.find("{{") {
        Some(at) => Err(format!(
            "{}: unknown placeholder {}",
            page.id,
            out[at..].lines().next().unwrap_or_default()
        )
        .into()),
        None => Ok(out),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEMPLATE: &str = r#"<html data-page="{{page}}">
<title>{{title}}</title>
<link rel="canonical" href="https://x/{{file}}">
<script data-for="home">old()</script>
<a href="./" data-nav="home">led-setter</a>
<a href="tray.html" data-nav="tray">Tray</a>
<section class="page" id="home" data-title="Home &amp; hearth" data-description="H" hidden>
</section>
<section class="page" id="tray" data-title="Tray" data-description="T" hidden>
<p id="note" hidden></p>
</section>
"#;

    fn page_of(id: &str) -> String {
        let list = pages(TEMPLATE).unwrap();
        render(TEMPLATE, list.iter().find(|p| p.id == id).unwrap()).unwrap()
    }

    #[test]
    fn each_page_shows_its_own_section_only_under_its_own_head() {
        let home = page_of("home");
        assert!(home.contains("<html data-page=\"home\">"));
        assert!(home.contains("<title>Home &amp; hearth</title>"));
        assert!(
            home.contains("href=\"https://x/\""),
            "the folder is the home page's address"
        );
        assert!(home.contains("data-description=\"H\">"));
        assert!(home.contains("data-description=\"T\" hidden>"));
        assert!(home.contains("data-nav=\"home\" aria-current=\"page\">"));
        assert!(home.contains("data-nav=\"tray\">"));

        let tray = page_of("tray");
        assert!(tray.contains("href=\"https://x/tray.html\""));
        assert!(tray.contains("data-description=\"H\" hidden>"));
        assert!(tray.contains("data-description=\"T\">"));
        assert!(
            tray.contains("<p id=\"note\" hidden>"),
            "only the section is unhidden"
        );
    }

    #[test]
    fn a_line_for_one_page_is_left_out_of_the_others() {
        assert!(page_of("home").contains("<script>old()</script>"));
        assert!(!page_of("tray").contains("old()"));
    }

    #[test]
    fn a_template_that_cannot_be_right_is_refused() {
        assert!(pages("<p>no pages</p>").is_err());
        assert!(pages(&TEMPLATE.replace("data-description=\"T\" hidden", "hidden")).is_err());
        assert!(
            pages(&TEMPLATE.replace("data-description=\"T\" hidden", "data-description=\"T\""))
                .is_err()
        );
        assert!(pages(&TEMPLATE.replace("id=\"tray\"", "id=\"../tray\"")).is_err());
        let odd = TEMPLATE.replace("{{title}}", "{{titel}}");
        assert!(render(&odd, &pages(&odd).unwrap()[0]).is_err());
    }

    #[test]
    fn the_real_template_gives_every_page_a_title_and_a_link() {
        let site = Path::new(env!("CARGO_MANIFEST_DIR")).join("../site");
        let template = read_template(&site).unwrap();
        let list = pages(&template).unwrap();
        let ids: Vec<&str> = list.iter().map(|p| p.id).collect();
        assert_eq!(
            ids,
            [
                "home",
                "layers",
                "effects",
                "presets",
                "share",
                "tray",
                "install",
                "questions"
            ]
        );
        for page in &list {
            let html = render(&template, page).unwrap();
            assert!(html.contains(&format!("<title>{}</title>", page.title)));
            assert_eq!(html.matches("aria-current=\"page\"").count(), 1);
            assert_eq!(html.matches("<!--").count(), html.matches("-->").count());
        }
        let mut titles: Vec<&str> = list.iter().map(|p| p.title).collect();
        titles.sort();
        titles.dedup();
        assert_eq!(titles.len(), list.len(), "every page has its own title");
    }
}
