# 4. Diagrammes de classes

Simplifiés : seuls les champs et fonctions utiles à la compréhension sont
montrés. `+` : public, `-` : privé au module ou au crate.

## Le document et son onglet

`Document` porte l'état d'un fichier ; `TabItem` y ajoute ce qui est propre à
l'affichage. Les deux modes lisent le même éditeur : changer de mode ne copie
rien et ne perd pas l'historique d'annulation.

```mermaid
classDiagram
    direction LR
    class MainArea {
        -tabs: Vec~TabItem~
        -loading: Vec~Loading~
        -active: usize
        +open(path)
        +open_match(OpenMatch)
        -save_tab(ix) Save
        -sync_parse(ix)
    }
    class TabItem {
        +document: Document
        +mode: ViewMode
        -locked: bool
        -parse: SharedParse
        -view: Option~TabView~
        -save: Option~Save~
        -is_unsaved() bool
    }
    class Document {
        +path: PathBuf
        +kind: FileKind
        +editor: EditorState
        +dirty: bool
        +format: FileFormat
        -saved: SavedText
        -stamp: Stamp
        +start_save() SaveJob
        +finish_save(Stamp)
        +on_disk() OnDisk
        +note_edit()
    }
    class SaveJob {
        +write() Stamp
    }
    class OnDisk {
        -stamp: Stamp
        -text: Rope
        +state() DiskState
        +is_changed() bool
    }
    class DiskState {
        <<enumeration>>
        Same
        Changed
        Gone
    }
    class ViewMode {
        <<enumeration>>
        Visual
        Source
    }
    class FileKind {
        <<enumeration>>
        Markdown
        PlainText
        Json
        Yaml
        Toml
        OtherText
        Binary
    }
    class EditorState {
        <<gpui-kit>>
    }
    MainArea *-- "0..*" TabItem
    TabItem *-- "1" Document
    TabItem --> "1" ViewMode
    Document *-- "1" EditorState
    Document --> "1" FileKind
    Document ..> SaveJob : crée
    Document ..> OnDisk : crée
    OnDisk ..> DiskState
```

## Le modèle Markdown, les défauts et les modifications

```mermaid
classDiagram
    direction TB
    class SharedParse {
        +note_edit(start, new_end, len)
        +sync(text, done) bool
    }
    class Parsed {
        -tree: SumTree~Chunk~
        +blocks() Iterator
        +headings() Iterator
        +marks_in(range) Iterator
        +folds() Vec~Fold~
        +reparse(text, change) Splice
    }
    class Block {
        +kind: BlockKind
        +depth: u8
        +quote: u8
        +inlines: Inlines
        -range: Range~u32~
    }
    class BlockKind {
        <<enumeration>>
        Heading
        Paragraph
        ListItem
        CodeBlock
        Table
        FrontMatter
        ...
    }
    class Mark {
        +range: Range~usize~
        +kind: MarkKind
    }
    class TextSource {
        <<interface>>
        +len() usize
        +byte(pos) u8
        +slice(range) str
    }
    class RopeText
    class MarkdownView {
        -doc: SharedParse
        -style: ViewStyle
        -cursor: Option~usize~
        -selection
    }
    class Rule {
        +id: str
        +aliases: str[]
        +description: str
        -check: fn
    }
    class Diagnostic {
        +rule: Rule
        +range: Range~usize~
        +message() String
        +is_fixable() bool
        +fix() Option~Transaction~
    }
    class Transaction {
        +edits: Vec~Edit~
        +selection: Option~Range~
        +span() Range
        +map_offset(offset) usize
    }
    class Edit {
        +range: Range~usize~
        +text: String
    }
    SharedParse o-- "1" Parsed
    MarkdownView --> "1" SharedParse
    Parsed *-- "0..*" Block
    Parsed *-- "0..*" Mark
    Block --> "1" BlockKind
    TextSource <|.. RopeText
    Parsed ..> TextSource : lit
    Diagnostic --> "1" Rule
    Rule ..> Parsed : examine
    Diagnostic ..> Transaction : propose
    Transaction *-- "0..*" Edit
```

**Pourquoi un arbre (`SumTree`) :** chaque élément garde sa position par
rapport au précédent. Une modification au début du fichier ne décale donc pas
les milliers de blocs qui suivent.

## Les panneaux

`Panel` est l'interface commune. `Dock` range des panneaux de types différents
sans les connaître, par `PanelHandle` : c'est le polymorphisme de Rust.

```mermaid
classDiagram
    direction TB
    class Panel {
        <<interface>>
        +panel_id() str
        +title() SharedString
        +icon() IconName
        +toggle_action() Action
        +keyboard_focus() Option~FocusHandle~
        +running() Vec~String~
    }
    class PanelHandle {
        <<interface>>
    }
    class Dock {
        -position: DockPosition
        -panels: Vec~PanelHandle~
        -active: usize
        -open: bool
        +add_panel(PanelHandle)
        +toggle_panel(id)
        +state() DockState
    }
    class Workspace {
        -main: MainArea
        -left: Dock
        -right: Dock
        -bottom: Dock
    }
    class FileTreePanel {
        -root: PathBuf
        -expanded: HashSet~PathBuf~
        -rows: Vec~Row~
        -state: TreeState
    }
    Workspace *-- "3" Dock
    Workspace *-- "1" MainArea
    Dock o-- "0..*" PanelHandle
    PanelHandle <|.. Panel : tout Panel en est un
    Panel <|.. FileTreePanel
    Panel <|.. SearchPanel
    Panel <|.. OutlinePanel
    Panel <|.. GitPanel
    Panel <|.. TerminalPanel
```
