//! Bölmeler: her sekme bir bölme ağacıdır. Yaprak bir terminal ya da dosyadır;
//! ara düğümler bölmeleri yan yana (`Row`) ya da alt alta (`Column`) dizer.

use std::path::{Path, PathBuf};

use gpui::{App, Entity, EntityId, SharedString};
use serde::{Deserialize, Serialize};

use super::folder_name;
use crate::{editor::FileView, git, terminal::TerminalView};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Axis {
    /// Yan yana (sağa böl).
    Row,
    /// Alt alta (aşağı böl).
    Column,
}

pub enum Content {
    /// `None` ise uykuda: kabuk henüz başlamadı.
    Terminal(Option<Entity<TerminalView>>),
    /// `None` ise dosya henüz okunmadı (sekme ilk açılınca okunur).
    File(PathBuf, Option<Entity<FileView>>),
}

/// Bölmede biten son komut.
#[derive(Clone)]
pub struct LastCommand {
    pub command: String,
    pub exit: i32,
    pub ms: u64,
}

pub struct Pane {
    pub id: u64,
    pub last: Option<LastCommand>,
    /// Arka planda uzun bir komut bitti; kullanıcı henüz bakmadı.
    pub attention: bool,
    pub content: Content,
    /// Terminalde kabuğun bulunduğu klasör; dosyada dosyanın klasörü.
    pub dir: PathBuf,
    pub branch: Option<SharedString>,
    pub name: Option<SharedString>,
    /// Terminal çıktısının kayıt kimliği (bkz. `history.rs`); ilk kayıtta verilir.
    pub history: Option<String>,
}

impl Pane {
    pub fn terminal(id: u64, dir: PathBuf) -> Self {
        let branch = git::branch(&dir).map(Into::into);
        Self { id, last: None, attention: false, content: Content::Terminal(None), dir, branch, name: None, history: None }
    }

    pub fn file(id: u64, path: PathBuf) -> Self {
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let branch = git::branch(&dir).map(Into::into);
        Self { id, last: None, attention: false, content: Content::File(path, None), dir, branch, name: None, history: None }
    }

    pub fn term(&self) -> Option<&Entity<TerminalView>> {
        match &self.content {
            Content::Terminal(t) => t.as_ref(),
            Content::File(..) => None,
        }
    }

    pub fn file_view(&self) -> Option<&Entity<FileView>> {
        match &self.content {
            Content::File(_, f) => f.as_ref(),
            Content::Terminal(_) => None,
        }
    }

    pub fn file_path(&self) -> Option<&Path> {
        match &self.content {
            Content::File(p, _) => Some(p),
            Content::Terminal(_) => None,
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self.content, Content::Terminal(_))
    }

    pub fn is_awake(&self) -> bool {
        match &self.content {
            Content::Terminal(t) => t.is_some(),
            Content::File(_, f) => f.is_some(),
        }
    }

    pub fn entity_id(&self) -> Option<EntityId> {
        match &self.content {
            Content::Terminal(t) => t.as_ref().map(|e| e.entity_id()),
            Content::File(_, f) => f.as_ref().map(|e| e.entity_id()),
        }
    }

    pub fn is_dirty(&self, cx: &App) -> bool {
        self.file_view().is_some_and(|f| f.read(cx).dirty)
    }

    /// Bölme adı: kullanıcı verdiyse o; dosyada dosya adı; terminalde programın başlığı
    /// (ör. "✳ Claude Code"), yoksa klasör adı.
    pub fn label(&self, cx: &App) -> SharedString {
        if let Some(n) = &self.name {
            return n.clone();
        }
        match &self.content {
            Content::File(path, view) => match view {
                Some(v) => v.read(cx).title(),
                None => path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default().into(),
            },
            Content::Terminal(Some(t)) => {
                let title = t.read(cx).title.clone();
                if !title.is_empty() && title.as_ref() != "PowerShell" { title } else { folder_name(&self.dir) }
            }
            Content::Terminal(None) => folder_name(&self.dir),
        }
    }

    fn saved(&self) -> SavedNode {
        let name = self.name.as_ref().map(|n| n.to_string());
        match &self.content {
            Content::Terminal(_) => SavedNode::Terminal { dir: self.dir.clone(), name, history: self.history.clone() },
            Content::File(path, _) => SavedNode::File { path: path.clone(), name },
        }
    }
}

pub enum Node {
    Leaf(Pane),
    /// `sizes`: çocukların oransal genişlikleri (ayırıcı sürüklenerek değişir).
    Split { id: u64, axis: Axis, children: Vec<Node>, sizes: Vec<f32> },
}

impl Node {
    pub fn leaves(&self) -> Vec<&Pane> {
        let mut out = Vec::new();
        fn walk<'a>(n: &'a Node, out: &mut Vec<&'a Pane>) {
            match n {
                Node::Leaf(p) => out.push(p),
                Node::Split { children, .. } => children.iter().for_each(|c| walk(c, out)),
            }
        }
        walk(self, &mut out);
        out
    }

    pub fn leaves_mut(&mut self) -> Vec<&mut Pane> {
        let mut out = Vec::new();
        fn walk<'a>(n: &'a mut Node, out: &mut Vec<&'a mut Pane>) {
            match n {
                Node::Leaf(p) => out.push(p),
                Node::Split { children, .. } => children.iter_mut().for_each(|c| walk(c, out)),
            }
        }
        walk(self, &mut out);
        out
    }

    pub fn find(&self, id: u64) -> Option<&Pane> {
        self.leaves().into_iter().find(|p| p.id == id)
    }

    pub fn find_mut(&mut self, id: u64) -> Option<&mut Pane> {
        self.leaves_mut().into_iter().find(|p| p.id == id)
    }

    /// `target` bölmesinin yanına `new` bölmesini ekler. Bulunamazsa bölmeyi geri verir.
    /// `split_id` gerekirse oluşturulacak ara düğümün kimliğidir.
    #[allow(clippy::result_large_err)]
    pub fn split(&mut self, target: u64, axis: Axis, new: Pane, split_id: u64) -> Result<(), Pane> {
        match self {
            Node::Leaf(p) if p.id == target => {
                let old = std::mem::replace(self, Node::Split { id: split_id, axis, children: Vec::new(), sizes: vec![1., 1.] });
                if let Node::Split { children, .. } = self {
                    children.push(old);
                    children.push(Node::Leaf(new));
                }
                Ok(())
            }
            Node::Leaf(_) => Err(new),
            Node::Split { axis: a, children, sizes, .. } => {
                let mut new = new;
                for i in 0..children.len() {
                    // Aynı yönde bölünmüş bir grubun içindeyse yeni bölme kardeş olur
                    // (bölünen bölmenin payı ikiye ayrılır).
                    if *a == axis && matches!(&children[i], Node::Leaf(p) if p.id == target) {
                        children.insert(i + 1, Node::Leaf(new));
                        let half = sizes[i] / 2.;
                        sizes[i] = half;
                        sizes.insert(i + 1, half);
                        return Ok(());
                    }
                    match children[i].split(target, axis, new, split_id) {
                        Ok(()) => return Ok(()),
                        Err(n) => new = n,
                    }
                }
                Err(new)
            }
        }
    }

    /// Bölmeyi ağaçtan çıkarır (kökteki tek yaprak çıkarılamaz). Tek çocuğu kalan
    /// ara düğüm o çocuğa dönüşür.
    pub fn remove(&mut self, id: u64) -> Option<Pane> {
        let Node::Split { children, sizes, .. } = self else { return None };
        let mut removed = None;
        if let Some(i) = children.iter().position(|c| matches!(c, Node::Leaf(p) if p.id == id)) {
            if let Node::Leaf(p) = children.remove(i) {
                removed = Some(p);
            }
            // Boşalan pay komşuya geçer.
            let freed = sizes.remove(i);
            if let Some(n) = sizes.get_mut(i.saturating_sub(1)) {
                *n += freed;
            }
        } else {
            for c in children.iter_mut() {
                if let Some(p) = c.remove(id) {
                    removed = Some(p);
                    break;
                }
            }
        }
        if removed.is_some() && children.len() == 1 {
            let only = children.pop().unwrap();
            *self = only;
        }
        removed
    }

    /// Ara düğümün oranları (ayırıcı sürüklenirken).
    pub fn sizes_mut(&mut self, split: u64) -> Option<&mut Vec<f32>> {
        match self {
            Node::Leaf(_) => None,
            Node::Split { id, sizes, children, .. } => {
                if *id == split {
                    return Some(sizes);
                }
                children.iter_mut().find_map(|c| c.sizes_mut(split))
            }
        }
    }

    pub fn saved(&self) -> SavedNode {
        match self {
            Node::Leaf(p) => p.saved(),
            Node::Split { axis, children, sizes, .. } => {
                SavedNode::Split { axis: *axis, children: children.iter().map(Node::saved).collect(), sizes: sizes.clone() }
            }
        }
    }

    /// Kayıttan ağaç kurar; artık var olmayan klasör ve dosyalar atlanır.
    pub fn restore(saved: SavedNode, next_id: &mut u64) -> Option<Node> {
        let mut id = || {
            *next_id += 1;
            *next_id
        };
        match saved {
            SavedNode::Terminal { dir, name, history } => dir.is_dir().then(|| {
                let mut p = Pane::terminal(id(), dir);
                p.name = name.map(Into::into);
                p.history = history;
                Node::Leaf(p)
            }),
            SavedNode::File { path, name } => path.is_file().then(|| {
                let mut p = Pane::file(id(), path);
                p.name = name.map(Into::into);
                Node::Leaf(p)
            }),
            SavedNode::Split { axis, children, sizes } => {
                let count = children.len();
                let mut kept = Vec::new();
                let mut kept_sizes = Vec::new();
                for (i, c) in children.into_iter().enumerate() {
                    if let Some(n) = Node::restore(c, next_id) {
                        kept.push(n);
                        kept_sizes.push(if sizes.len() == count { sizes[i].max(0.05) } else { 1. });
                    }
                }
                match kept.len() {
                    0 => None,
                    1 => kept.pop(),
                    _ => {
                        *next_id += 1;
                        Some(Node::Split { id: *next_id, axis, children: kept, sizes: kept_sizes })
                    }
                }
            }
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum SavedNode {
    Terminal {
        dir: PathBuf,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        history: Option<String>,
    },
    File {
        path: PathBuf,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    Split {
        axis: Axis,
        children: Vec<SavedNode>,
        #[serde(default)]
        sizes: Vec<f32>,
    },
}

impl SavedNode {
    /// Çıktı kayıt kimliklerini siler (kayıtlı yapılandırmalar başka bölmelerle paylaşmasın).
    pub fn strip_history(&mut self) {
        match self {
            SavedNode::Terminal { history, .. } => *history = None,
            SavedNode::File { .. } => {}
            SavedNode::Split { children, .. } => children.iter_mut().for_each(SavedNode::strip_history),
        }
    }

    /// Ağaçtaki çıktı kayıt kimlikleri.
    pub fn history_ids(&self, out: &mut Vec<String>) {
        match self {
            SavedNode::Terminal { history: Some(h), .. } => out.push(h.clone()),
            SavedNode::Split { children, .. } => children.iter().for_each(|c| c.history_ids(out)),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaf(id: u64) -> Node {
        Node::Leaf(pane(id))
    }
    fn pane(id: u64) -> Pane {
        Pane::terminal(id, PathBuf::new())
    }
    fn ids(n: &Node) -> Vec<u64> {
        n.leaves().iter().map(|p| p.id).collect()
    }

    #[test]
    fn split_and_remove() {
        let mut root = leaf(1);
        assert!(root.split(1, Axis::Row, pane(2), 100).is_ok());
        assert!(root.split(2, Axis::Row, pane(3), 101).is_ok());
        // Aynı yönde: kardeş olarak eklenir, iç içe değil.
        match &root {
            Node::Split { children, .. } => assert_eq!(children.len(), 3),
            _ => panic!(),
        }
        assert!(root.split(2, Axis::Column, pane(4), 102).is_ok());
        assert_eq!(ids(&root), vec![1, 2, 4, 3]);
        assert!(root.remove(4).is_some());
        assert!(root.remove(2).is_some());
        assert!(root.remove(3).is_some());
        assert!(matches!(root, Node::Leaf(_)));
        assert!(root.remove(1).is_none());
    }

    #[test]
    fn saved_round_trip_toml() {
        let saved = SavedNode::Split {
            axis: Axis::Row,
            children: vec![
                SavedNode::Terminal { dir: PathBuf::from("C:\\"), name: None, history: Some("abc-1".into()) },
                SavedNode::File { path: PathBuf::from("C:\\a.txt"), name: Some("x".into()) },
            ],
            sizes: vec![0.3, 0.7],
        };
        #[derive(Serialize, Deserialize)]
        struct W {
            layout: SavedNode,
        }
        let text = toml::to_string(&W { layout: saved }).unwrap();
        let back: W = toml::from_str(&text).unwrap();
        assert!(matches!(back.layout, SavedNode::Split { ref children, .. } if children.len() == 2));
    }
}
