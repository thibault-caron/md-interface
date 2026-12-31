# 2. Interface

Schémas **faits après coup** d'après l'application : ils décrivent ce qui
existe.

## Zoning

```text
┌──────────────┬──────────────────────────────────┬──────────────┐
│              │ Onglets             Mode, verrou │              │
│ Volet gauche ├──────────────────────────────────┤ Volet droit  │
│ Fichiers     │                                  │ Plan         │
│ Recherche    │        Zone principale           │ Git          │
│              │        (document)                │ (Terminal)   │
│              ├──────────────────────────────────┤              │
│              │ Volet bas : Terminal             │              │
├──────────────┴──────────────────────────────────┴──────────────┤
│ Barre d'état                                                   │
└────────────────────────────────────────────────────────────────┘
```

Le document est toujours visible. Les trois volets s'ouvrent et se ferment
séparément, et leur taille est retenue.

## Wireframes

**Lecture et édition (mode Visual)**

```text
┌────────────────┬───────────────────────────────┬───────────────┐
│[Files] Search  │ notes.md ×  todo.md ●  [L][V][S]│[Outline] Git │
│ ▾ docs         │                               │ [ Filtrer   ] │
│   ▸ images     │   Titre du document           │ ▾ Titre       │
│   notes.md     │                               │     Partie 1  │
│   todo.md      │   Un paragraphe **mis en      │     Partie 2  │
│ README.md      │   forme**, un lien.           │               │
│                │   ☐ une tâche                 │               │
├────────────────┴───────────────────────────────┴───────────────┤
│[F][R] ⚠ 3                      Ln 4, Col 12   120 mots  [T][O][G]│
└────────────────────────────────────────────────────────────────┘
 L : verrou   V : Visual   S : Source   ● : modifié   ⚠ 3 : défauts
```

**Suppression de plusieurs fichiers**

```text
┌────────────────┐     ┌──────────────────────────────┐
│ ▾ docs         │     │ Move 2 items to the trash?   │
│  █notes.md█████│ ──► │                              │
│  █todo.md██████│     │   [Move to Trash]  [Cancel]  │
│ README.md      │     └──────────────────────────────┘
└────────────────┘
```

## Enchaînement des écrans

```mermaid
stateDiagram-v2
    [*] --> Fenetre : mdi [dossier ou fichier]
    state "Fenêtre d'un dossier" as Fenetre {
        [*] --> Vide
        Vide --> Lecture : ouvrir un fichier .md
        Vide --> Source : ouvrir un autre fichier texte
        Lecture --> Visual : déverrouiller
        Visual --> Lecture : verrouiller
        Lecture --> Source : Ctrl+2
        Visual --> Source : Ctrl+2
        Source --> Lecture : Ctrl+1
        Source --> Visual : Ctrl+3
        Lecture --> Image : clic sur une image
        Image --> Lecture : Échap
        Source --> Diff : clic dans le panneau Git
        Diff --> Source : Échap
    }
    Fenetre --> Palette : F1
    Palette --> Fenetre : commande ou Échap
    Fenetre --> Question : fermer avec du texte non enregistré
    Question --> Fenetre : annuler
    Question --> [*] : enregistrer ou abandonner
```

L'image s'ouvre aussi depuis Visual (bouton au coin de l'image), et le diff
depuis tous les modes.

## Charte graphique

| Élément | Choix |
|---|---|
| Thème | Sombre par défaut, clair au choix (thèmes de gpui-component) |
| Texte en sombre | `#C8C8C8`, plus doux que le blanc du thème |
| Police de l'interface et du texte | Inter, incluse |
| Police du code | JetBrains Mono NL (sans ligatures), incluse |
| Fichiers | Dossier bleu, Markdown vert, JSON jaune, YAML violet, TOML cyan ; grisé si non lisible |
| Logo | M coupé d'un I, orange `#CE422B` sur `#262626` |
| Icônes | Lucide, toujours avec une infobulle (nom et raccourci) |

## Adaptation à l'usage et à la taille

- Une petite fenêtre réduit les volets ; leur taille choisie est gardée.
- La colonne de texte a une largeur maximale ; les images s'y adaptent.
- `Ctrl+=` / `Ctrl+-` changent la taille du texte ; celle de l'interface est
  un réglage séparé.

## Accessibilité

| Point | État |
|---|---|
| Clavier | Tous les panneaux ont un raccourci ; palette des commandes (`F1`) |
| Limite connue | Redimensionner un volet demande la souris |
| Taille du texte | Réglable, interface et contenu |
| Information par la couleur seule | Non pour les fichiers (l'extension est écrite) ni les défauts (soulignés et comptés) |
| Lecteur d'écran | Rôles donnés par gpui-kit (arbre, lignes) ; **non testé** |
| Contraste | **À mesurer** (RGAA : 4,5:1 pour le texte) |
