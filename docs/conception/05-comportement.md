# 5. Comportement : séquences, états, activité

## Ouvrir un fichier depuis l'arbre

Le panneau ne connaît pas la zone principale : il émet un événement, que `app`
transmet.

```mermaid
sequenceDiagram
    actor U as Utilisateur
    participant T as FileTreePanel
    participant W as Workspace (app)
    participant M as MainArea
    participant D as Tâche de fond
    U->>T: clic sur notes.md
    T-->>W: événement OpenMatch(chemin)
    W->>M: open_match(chemin)
    alt déjà ouvert
        M->>M: active son onglet
    else nouveau
        M->>M: ajoute un onglet « en chargement »
        M->>D: LoadedFile::read(chemin)
        D-->>M: texte, fins de ligne, date
        M->>M: crée Document et TabItem
        M->>M: analyse (en fond au-delà de 256 Ko)
        M-->>U: document affiché, verrouillé
    end
```

## Taper une touche

L'objectif est que le coût ne dépende pas de la taille du fichier.

```mermaid
sequenceDiagram
    actor U as Utilisateur
    participant E as EditorState (gpui-kit)
    participant M as MainArea
    participant P as SharedParse
    participant L as Lint (fond)
    U->>E: touche
    E-->>M: InputEditsEvent(zone modifiée)
    M->>M: Document.note_edit : modifié ?
    M->>P: note_edit(zone)
    M->>P: sync(texte)
    alt zone de moins de 256 Ko
        P->>P: réanalyse la zone seulement
        P-->>M: vrai
        M-->>U: image suivante à jour
    else grande zone
        P->>P: analyse complète en fond
        Note over P,M: l'ancienne analyse sert en attendant
        P-->>M: terminé, puis sync à nouveau
    end
    M->>L: programmé après une pause de frappe
    L-->>M: défauts trouvés
    M-->>U: soulignements et compteur
```

## Enregistrer un fichier

```mermaid
sequenceDiagram
    actor U as Utilisateur
    participant M as MainArea
    participant Doc as Document
    participant D as Tâche de fond
    participant F as Disque
    U->>M: Ctrl+S
    M->>Doc: start_save()
    Doc-->>M: SaveJob (copie du texte)
    M->>M: attend l'enregistrement précédent
    M->>D: vérifie puis écrit
    D->>F: date, taille, contenu si besoin
    alt inchangé sur le disque
        D->>F: écrit un fichier temporaire
        D->>F: renomme sur l'original
        D-->>M: Stamp (date, taille)
        M->>Doc: finish_save(Stamp)
        M-->>U: « Saved »
    else changé par un autre programme
        D-->>M: SaveJob rendu
        M->>U: écraser ?
        alt oui
            M->>D: write()
            D->>F: écrit et renomme
            M->>Doc: finish_save(Stamp)
        else non
            M->>Doc: finish_save(rien) : reste modifié
        end
    end
```

## Corriger tous les défauts

```mermaid
sequenceDiagram
    actor U as Utilisateur
    participant M as MainArea
    participant L as mdi_lint (fond)
    participant T as Transaction
    participant E as EditorState
    U->>M: « Fix all lint »
    opt les défauts affichés ne sont plus à jour
        M->>L: analyse une copie du texte
        L-->>M: défauts
    end
    alt texte inchangé depuis la copie
        M->>L: fix_all(défauts)
        L-->>M: Transaction
        M->>T: apply(éditeur)
        T->>E: un seul remplacement
        E-->>U: texte corrigé, un seul Ctrl+Z l'annule
    else l'utilisateur a tapé
        M->>M: rien n'est corrigé
    end
```

## États d'un document ouvert

```mermaid
stateDiagram-v2
    [*] --> Chargement : ouvrir
    Chargement --> Erreur : illisible ou pas UTF-8
    Erreur --> [*]
    Chargement --> Enregistre : lu
    state "Enregistré" as Enregistre
    state "Modifié" as Modifie
    state "Écriture" as Ecriture
    state "Conflit" as Conflit
    state "Supprimé du disque" as Supprime
    Enregistre --> Modifie : frappe ou commande
    Modifie --> Enregistre : annuler jusqu'au texte enregistré
    Modifie --> Ecriture : Ctrl+S
    Ecriture --> Enregistre : réussie
    Ecriture --> Modifie : échec ou frappe entre-temps
    Ecriture --> Conflit : changé par un autre programme
    Conflit --> Ecriture : écraser
    Conflit --> Modifie : annuler
    Enregistre --> Enregistre : changé ailleurs, relu
    Enregistre --> Supprime : fichier supprimé
    Supprime --> Ecriture : Ctrl+S
    Enregistre --> [*] : fermer
    Modifie --> [*] : fermer et confirmer
```

## Activité : mettre des fichiers à la corbeille

```mermaid
flowchart TD
    A([Touche Suppr ou menu]) --> B{Une question<br/>est déjà posée ?}
    B -- oui --> Z([Fin])
    B -- non --> C[Retirer ce qui est déjà dans<br/>un dossier sélectionné]
    C --> D{Confirmer ?}
    D -- non --> Z
    D -- oui --> E[Déplacer chaque élément<br/>vers la corbeille, en fond]
    E --> F{Tous déplacés ?}
    F -- oui --> G[Choisir la ligne à sélectionner ensuite]
    F -- non --> H[Avertir : élément gardé, et pourquoi]
    G --> I[Relire le dossier]
    H --> I
    I --> Z
```
