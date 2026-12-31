# 6. Données enregistrées

**mdi n'a pas de base de données**, et n'en simule pas une : les documents sont
des fichiers ordinaires, lisibles par tout autre programme.

mdi garde seulement un état local, en JSON.

| Fichier | Écrit par | Contenu |
|---|---|---|
| `settings.json` | L'utilisateur | Réglages, avec commentaires ; relu à l'enregistrement |
| `state.json` | mdi | Dossiers récents et ouverts, tailles des volets |
| `sessions/<nom>-<empreinte>.json` | mdi | Un par dossier : onglets et volets ; 100 au plus |
| `instance.json`, `instance.lock` | mdi | Port et secret de l'instance en cours |
| Cache des images | mdi | Images web, 30 jours, 200 Mo au plus |

## Modèle conceptuel

```mermaid
erDiagram
    ETAT_APPLICATION ||--o{ DOSSIER_RECENT : "retient (20 au plus)"
    ETAT_APPLICATION ||--o{ TAILLE_VOLET : retient
    DOSSIER_RECENT ||--o| SESSION : "a laissé"
    SESSION ||--o{ ONGLET : contient
    SESSION ||--|{ VOLET : "a trois"
    ONGLET }o--|| FICHIER : montre
    SESSION {
        texte dossier
        entier onglet_actif
    }
    ONGLET {
        chemin path
        texte mode "Visual, Source"
        booleen locked
        intervalle selection
        entier top "première ligne visible"
    }
    VOLET {
        booleen open
        texte panel
    }
    TAILLE_VOLET {
        texte nom
        decimal pixels
    }
    DOSSIER_RECENT {
        chemin path
    }
    FICHIER {
        chemin path
    }
```

## Intégrité et confidentialité

- **Écriture atomique**, comme pour les documents.
- **Fichier abîmé :** `state.json` invalide est mis de côté (`.bad`), et mdi
  démarre avec les valeurs par défaut.
- **Texte non enregistré :** il n'est pas dans la session ; mdi pose la question
  avant de quitter.
- **Données personnelles :** les chemins des dossiers et fichiers ouverts
  restent sur la machine. Seules les images web sont
  demandées à leur serveur.
- **Mode portable :** ces fichiers sont à côté du programme, avec des chemins
  relatifs quand ils sont sur le même disque.
