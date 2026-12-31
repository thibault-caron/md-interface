# 3. Architecture logicielle

## Choix principal

| Solution | Pour | Contre | Décision |
|---|---|---|---|
| Extension de Zed | Peu de code | Ne peut pas dessiner un mode visuel | Écartée |
| Tauri et CodeMirror | Mode visuel presque tout fait | Navigateur embarqué : mémoire, vitesse | Écartée |
| **Rust et GPUI** | Rapide, sobre, dessin sur la carte graphique | Interface peu documentée, éditeur visuel à écrire | **Retenue** |

mdi est une application de bureau **locale** : elle n'a ni serveur ni base de
données. Son architecture est **en couches**, avec des modules réutilisables.

## Contexte

```mermaid
flowchart LR
    U["Utilisateur"] <--> M["mdi"]
    M <--> F["Fichiers du projet"]
    M <--> C["Réglages, sessions, cache"]
    M -->|lance| G["git"]
    M -->|lance| S["Shell"]
    M -->|lance, option| V["Moteurs de voix"]
    M -->|HTTPS ou HTTP| W["Serveurs d'images"]
    G <--> R["Dépôt distant"]
```

## Couches et modules

Chaque boîte est un module compilé à part (*crate*). Une flèche veut dire
« dépend de » ; le compilateur refuse toute autre dépendance non déclarée.

```mermaid
flowchart TB
    subgraph L1["Assemblage"]
        app
    end
    subgraph L2["Présentation"]
        main_area
        panel_tree
        panel_search
        panel_outline
        panel_git
        panel_terminal
        markdown_view["mdi_markdown_view"]
    end
    subgraph L3["Contrats et état de l'application"]
        core["mdi_core"]
        shared
    end
    subgraph L4["Métier, sans interface"]
        lint["mdi_lint"]
        markdown["mdi_markdown"]
        text["mdi_text"]
        search["mdi_search"]
        speech["mdi_speech"]
    end
    app --> main_area & panel_tree & panel_search & panel_outline & panel_git & panel_terminal
    app --> core
    app -. option .-> speech
    main_area --> markdown_view & lint & markdown & core
    panel_tree --> core
    panel_git --> core
    panel_terminal --> core
    panel_search --> core & search
    panel_outline --> core & markdown
    markdown_view --> markdown
    lint --> markdown & text
    markdown --> text
    core --> shared & text
```

`shared` est aussi utilisé directement par les modules de présentation (sauf
`mdi_markdown_view`) et par `app` ; ces flèches sont omises. Les panneaux ne se
connaissent pas : `app` relie leurs événements. Chacun peut être retiré à la
compilation.

## Rôle de chaque couche, et sa part dans la sécurité

| Couche | Rôle | Sécurité |
|---|---|---|
| Assemblage (`app`) | Fenêtres, raccourcis, liens entre panneaux, réseau | Une seule instance, jointe par un port local avec un secret ; seul module qui utilise le réseau |
| Présentation | Affiche, reçoit les actions | Verrou de lecture ; confirmation avant suppression, abandon ou écrasement |
| Contrats et état | Document, réglages, sessions | Écriture atomique ; refus des fichiers en lecture seule ; un réglage invalide n'annule que lui-même |
| Métier | Analyse, défauts, recherche | Aucun accès à l'interface ; HTML limité à une liste de balises, le reste est montré comme du texte |

### Risques étudiés (disponibilité, intégrité, confidentialité, preuve)

| Risque | Critère | Réponse |
|---|---|---|
| Coupure pendant l'enregistrement | Intégrité | Fichier temporaire puis renommage |
| Fichier changé par un autre programme | Intégrité | Comparaison avant d'écrire, question à l'utilisateur |
| Suppression par erreur | Disponibilité | Confirmation, puis corbeille du système |
| Document piégé (HTML, script) | Intégrité | Rien n'est exécuté : pas de moteur web |
| Image distante qui révèle la lecture | Confidentialité | Réglage `web_images` ; 32 Mo par image au plus |
| Autre programme qui envoie des ordres à mdi | Intégrité | Port de la machine seulement, secret lisible par l'utilisateur seul |
| Bibliothèque compromise ou licence interdite | Intégrité | Versions figées (`Cargo.lock`), licences vérifiées à la publication ; **audit de vulnérabilités à ajouter** |

La preuve (qui a fait quoi) repose sur git, hors de mdi.

## Patrons de conception

| Patron | Où | Pourquoi |
|---|---|---|
| Observateur | Événements `OpenMatch`, `OutlineChanged`... reliés par `app` | Les panneaux restent indépendants |
| Commande | `Transaction` | Toute modification par le code s'annule en une fois |
| Façade | `gpui-kit`, `shared::trash` | Remplacer une bibliothèque à un seul endroit |
| Adaptateur | `TextSource` | L'analyseur lit une chaîne ou le texte de l'éditeur, sans copie |
| Stratégie | `Rule` et sa fonction `check` | Ajouter une règle sans toucher au moteur |
| Médiateur | `Workspace` | Un seul endroit relie les panneaux |

## Déploiement

```mermaid
flowchart LR
    subgraph GH["GitHub"]
        R["Dépôt"] -->|push| CI["CI Windows : check, clippy, tests"]
        R -->|étiquette v*| REL["Publication"]
        REL --> B1["Ubuntu 22.04"]
        REL --> B2["Windows"]
        B1 & B2 --> D["Version en brouillon"]
    end
    D -->|vérification et publication à la main| U["Poste de l'utilisateur"]
    subgraph U["Poste de l'utilisateur"]
        X["mdi, un exécutable"]
        CF["Réglages et sessions"]
        X --> CF
    end
```

## Éco-conception

La sobriété est un objectif du projet, et elle est mesurée.

| Principe | Application | Effet |
|---|---|---|
| Ne calculer que le nécessaire | Après une touche, seule la zone modifiée est analysée | < 0,1 ms au lieu de 13 ms |
| Ne dessiner que le visible | Liste virtualisée | Coût indépendant de la longueur du fichier |
| Ne pas dupliquer | Une analyse partagée par l'affichage, les défauts et le plan | Une analyse au lieu de trois |
| Limiter la mémoire | Images décodées à la taille affichée, 128 Mo au plus | La mémoire ne suit pas le nombre d'images |
| Limiter le réseau | Images gardées en cache 30 jours | Pas de nouveau téléchargement à chaque ouverture |
| Livrer léger | Réglages de compilation | 43,5 Mo au lieu de 60,3 Mo |
| Garder les anciens systèmes | glibc 2.35 | Compatible Ubuntu 22.04 |
