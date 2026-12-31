# 1. Analyse des besoins

## Contexte et objectif

Les éditeurs Markdown existants obligent à choisir. Obsidian et VS Code
offrent un bon rendu, mais reposent sur un navigateur embarqué. Zed est rapide
et léger, mais ses extensions ne peuvent pas ajouter un mode d'édition
visuelle.

**Objectif :** un éditeur de bureau centré sur le Markdown, qui affiche et
modifie le texte mis en forme, avec les outils d'un projet (fichiers,
recherche, git, terminal), en restant rapide sur de gros fichiers.

## Limites du système

| Dans le périmètre | Hors périmètre |
|---|---|
| Fichiers Markdown et texte, en local | Édition à plusieurs, synchronisation, compte en ligne |
| Linux et Windows | macOS (non testé), mobile, web |
| git, par le programme `git` installé | Branches et fusion dans l'interface (par le terminal) |
| Voix, par des programmes locaux | Service de voix en ligne |

## Acteurs

| Acteur | Rôle |
|---|---|
| **Utilisateur** | Écrit, lit et organise ses fichiers. Seul acteur humain |
| Système de fichiers | Contient les fichiers, signale ceux qu'un autre programme change |
| Programme `git` | État du dépôt, commits, échanges avec le dépôt distant |
| Shell | Programme lancé dans le terminal |
| Serveurs web | Fournissent les images distantes d'un document |
| Moteurs de voix | Lecture et dictée (option) |

## Cas d'utilisation

```mermaid
flowchart LR
    U(["Utilisateur"])
    subgraph mdi["mdi"]
        direction TB
        E1(["Ouvrir un dossier ou un fichier"])
        E2(["Lire un document mis en forme"])
        E3(["Modifier en mode Visual"])
        E4(["Modifier le texte source"])
        E5(["Enregistrer"])
        E6(["Corriger les défauts de Markdown"])
        E7(["Organiser les fichiers"])
        E8(["Chercher et remplacer dans le dossier"])
        E9(["Suivre les versions"])
        E10(["Lancer des commandes"])
        E11(["Écouter ou dicter un texte"])
        E12(["Régler un conflit avec le disque"])
    end
    FS["Système de fichiers"]
    GIT["Programme git"]
    SH["Shell"]
    WEB["Serveurs web"]
    TTS["Moteurs de voix"]
    U --- E1 & E2 & E3 & E4 & E5 & E6 & E7 & E8 & E9 & E10 & E11
    E12 -. "étend" .-> E5
    E1 --- FS
    E5 --- FS
    E7 --- FS
    E8 --- FS
    E9 --- GIT
    E10 --- SH
    E2 --- WEB
    E11 --- TTS
```

Mermaid n'a pas de diagramme de cas d'utilisation : celui-ci en reprend les
conventions avec un organigramme.

## Exigences fonctionnelles

| N° | En tant qu'utilisateur, je veux... | afin de... | Priorité | État |
|---|---|---|---|---|
| F1 | ouvrir un dossier et ses fichiers en onglets | travailler sur un projet | Indispensable | Fait |
| F2 | lire un document mis en forme, sans risque de le modifier | me concentrer sur le contenu | Indispensable | Fait |
| F3 | modifier directement le texte mis en forme | ne pas voir la syntaxe | Indispensable | Fait |
| F4 | passer au texte source sans perdre ma place | tout contrôler | Indispensable | Fait |
| F5 | ne jamais perdre de texte sans avertissement | travailler en confiance | Indispensable | Fait |
| F6 | être averti des défauts de Markdown et les corriger | garder des fichiers propres | Importante | Fait |
| F7 | créer, renommer, supprimer un ou plusieurs fichiers | organiser le projet | Importante | Fait |
| F8 | chercher et remplacer dans tout le dossier | retrouver une information | Importante | Fait |
| F9 | voir les changements, valider et pousser avec git | suivre mes versions | Importante | Fait |
| F10 | ouvrir un terminal dans la fenêtre | ne pas changer d'application | Importante | Fait |
| F11 | retrouver mes onglets à la réouverture | reprendre où j'en étais | Importante | Fait |
| F12 | insérer un modèle de document | gagner du temps | Souhaitable | Fait |
| F13 | écouter et dicter un texte | relire autrement, écrire sans clavier | Souhaitable | Fait (option) |
| F14 | valider seulement certaines lignes avec git | faire des commits précis | Souhaitable | Reporté |

## Exigences non fonctionnelles

| N° | Exigence | Critère mesurable | Mesure |
|---|---|---|---|
| N1 | Rapidité de frappe | Analyse après une touche sans gêne visible (< 16 ms, une image à 60 Hz) | < 0,1 ms sur 8,5 Mo |
| N2 | Gros fichiers | Ouvrir un fichier de 9 Mo sans figer l'interface | 13 ms d'analyse, hors du fil de l'interface |
| N3 | Mémoire | Rester sobre | 16 Mo privés (petit fichier), 69 Mo (9 Mo de texte) |
| N4 | Taille | Un seul exécutable | 43,5 Mo |
| N5 | Fiabilité | Un enregistrement interrompu n'abîme pas le fichier | Fichier temporaire, puis renommage |
| N6 | Confidentialité | Pas de compte ni de télémétrie | Réseau : images des documents (réglage), et `git` à la demande |
| N7 | Clavier | Les actions courantes se font sans souris | Palette `F1`, liste des raccourcis |
| N8 | Portabilité | Linux et Windows | Vérifié sous Windows à chaque envoi (CI) |

Mesures : `docs/performance.md` et `docs/binary-size.md`.

## Cas détaillé : enregistrer un fichier

| | |
|---|---|
| **Acteur** | Utilisateur |
| **Déclencheur** | `Ctrl+S` |
| **Précondition** | Un fichier est ouvert dans l'onglet actif |
| **Postcondition** | Le fichier contient le texte au moment de la demande ; l'onglet n'est plus marqué modifié, sauf frappe entre-temps |

**Scénario nominal**

1. L'utilisateur demande l'enregistrement.
2. mdi prend une copie du texte et attend les enregistrements précédents.
3. mdi vérifie que le fichier n'a pas changé sur le disque.
4. mdi écrit un fichier temporaire, puis le renomme à la place de l'original.
5. mdi affiche « Saved ».

**Variantes**

- **3a. Un autre programme a changé le fichier :** mdi demande s'il faut
  l'écraser. Si non, rien n'est écrit et l'onglet reste modifié.
- **4a. Échec** (lecture seule, disque plein) : l'erreur est affichée,
  l'original est intact, le texte reste dans l'onglet.
- **5a. L'utilisateur a tapé pendant l'écriture :** l'onglet reste modifié.

Séquence correspondante : [5. Comportement](05-comportement.md#enregistrer-un-fichier).
