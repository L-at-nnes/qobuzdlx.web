// La traduction française : mêmes clés que l'anglais, vérifiées par le compilateur.
// Typographie française : espace insécable avant « : », « ? » et « ; », guillemets « ».

import type { Key } from './en';
import type { Message } from './index.svelte';

export const fr: Record<Key, Message> = {
	// ─── Application ───
	'app.name': 'QobuzDLX',
	'nav.search': 'Recherche',
	'nav.downloads': 'Téléchargements',
	'nav.settings': 'Réglages',
	'nav.label': 'Principal',
	'nav.queue': '{count} dans la file',
	'nav.skip': 'Aller au contenu',
	'theme.system': 'Système',
	'theme.light': 'Clair',
	'theme.dark': 'Sombre',
	'theme.label': 'Apparence',
	'language.label': 'Langue',
	'common.loading': 'Chargement',
	'common.save': 'Enregistrer',
	'common.cancel': 'Annuler',
	'common.close': 'Fermer',
	'common.remove': 'Retirer',
	'common.retry': 'Réessayer',
	'common.continue': 'Continuer',
	'common.yes': 'Oui',
	'common.no': 'Non',
	'common.optional': 'facultatif',
	'common.show': 'Afficher',
	'common.hide': 'Masquer',
	'common.unknown': 'Inconnu',
	'common.offline': 'Le serveur est injoignable. Nouvelle tentative en cours.',
	'boot.failed': "L'interface n'a pas pu démarrer.",

	// ─── Access ───
	'unlock.title': 'Cette installation est verrouillée',
	'unlock.lead': "Saisissez le mot de passe d'accès pour continuer.",
	'unlock.password': "Mot de passe d'accès",
	'unlock.submit': 'Déverrouiller',
	'unlock.wrong': 'Mot de passe incorrect.',
	'unlock.throttled': {
		one: 'Trop de tentatives. Réessayez dans {seconds} seconde.',
		other: 'Trop de tentatives. Réessayez dans {seconds} secondes.'
	},
	'unlock.lock': 'Verrouiller',

	// ─── Qobuz sign-in ───
	'signin.title': 'Connexion à Qobuz',
	'signin.lead':
		"Utilisez votre compte Qobuz. Le mot de passe est transmis à Qobuz et n'est pas conservé ; seul un jeton de session reste sur ce serveur.",
	'signin.email': 'Adresse e-mail',
	'signin.password': 'Mot de passe Qobuz',
	'signin.submit': 'Se connecter',
	'signin.withToken': 'Utiliser un jeton',
	'signin.withPassword': "Utiliser l'e-mail et le mot de passe",
	'signin.token': "Jeton d'authentification",
	'signin.tokenHelp':
		"Pour les comptes qui se connectent avec Google ou Apple. Dans le lecteur web de Qobuz, ouvrez les outils de développement du navigateur, allez dans Application, Stockage local, et copiez la valeur de « localuser », champ « token ».",
	'signin.tokenSubmit': 'Utiliser ce jeton',
	'signin.wrongCredentials': 'Qobuz a refusé ces identifiants.',
	'signin.invalidToken': 'Qobuz a refusé ce jeton.',
	'signin.missing': 'Renseignez les deux champs.',
	'signin.identifiers':
		'Les identifiants du lecteur web de Qobuz sont introuvables. Réessayez plus tard.',
	'signin.blocked':
		'Qobuz refuse les requêtes de ce réseau, avant même de regarder le compte. Un VPN ou un serveur hébergé en est la cause habituelle : connectez-vous depuis une autre connexion.',
	'signin.unavailable': 'Qobuz est injoignable. Réessayez dans un instant.',
	'shell.signedOut':
		"Non connecté à Qobuz. Ce qui attend reste dans la file et reprend dès la connexion.",
	'signin.expired': 'La session Qobuz a expiré. Reconnectez-vous.',
	'signin.restoring':
		"La session enregistrée attend la réponse de Qobuz. Elle se rouvrira d'elle-même dès que Qobuz sera joignable : rien à saisir.",
	'signin.signedInAs': 'Connecté en tant que {name}',

	// ─── Search ───
	'search.title': 'Recherche',
	'search.placeholder': 'Artiste, album, œuvre ou piste',
	'search.submit': 'Rechercher',
	'search.kind': 'Que chercher',
	'search.kind.albums': 'Albums',
	'search.kind.tracks': 'Pistes',
	'search.kind.artists': 'Artistes',
	'search.kind.playlists': 'Playlists',
	'search.hiRes': 'Hi-Res uniquement',
	'search.hiRes.hint': 'Au-delà de 16 bits ou 44,1 kHz',
	'search.searching': 'Recherche en cours',
	'search.failed': 'La recherche a échoué.',
	'search.none': 'Aucun résultat pour « {query} ».',
	'search.noneHiRes':
		'Aucun résultat Hi-Res parmi ceux-ci. Affichez tous les résultats pour en voir davantage.',
	'search.empty.title': 'Trouvez de quoi garder',
	'search.empty.text':
		"Cherchez un artiste, un album ou une œuvre. Ouvrez une parution pour voir ses pistes avant de la télécharger.",
	'search.results': {
		one: '{count} résultat',
		other: '{count} résultats'
	},
	'search.resultsOf': '{shown} sur {total}',
	'search.loadMore': 'Afficher la suite',
	'search.sort': 'Trier par',
	'sort.relevance': 'Pertinence',
	'sort.titleAsc': 'Titre, de A à Z',
	'sort.titleDesc': 'Titre, de Z à A',
	'sort.artistAsc': 'Artiste, de A à Z',
	'sort.artistDesc': 'Artiste, de Z à A',
	'sort.albumAsc': 'Album, de A à Z',
	'sort.nameAsc': 'Nom, de A à Z',
	'sort.nameDesc': 'Nom, de Z à A',
	'sort.dateDesc': 'Plus récents d\'abord',
	'sort.dateAsc': 'Plus anciens d\'abord',
	'sort.qualityDesc': 'Meilleure qualité',
	'sort.tracksDesc': 'Plus de pistes',
	'sort.tracksAsc': 'Moins de pistes',
	'sort.albumsDesc': "Plus d'albums",
	'sort.albumsAsc': "Moins d'albums",
	'sort.labelAsc': 'Label, de A à Z',
	'sort.durationAsc': 'Plus courts d\'abord',
	'sort.durationDesc': 'Plus longs d\'abord',

	'row.tracks': {
		one: '{count} piste',
		other: '{count} pistes'
	},
	'row.albums': {
		one: '{count} album',
		other: '{count} albums'
	},
	'row.download': 'Télécharger',
	'row.downloadAll': 'Tout télécharger',
	'row.downloaded': 'Téléchargé',
	'row.queued': 'Dans la file',
	'row.open': 'Afficher les pistes',
	'row.close': 'Masquer les pistes',
	'row.openAlbums': 'Afficher les albums',
	'row.closeAlbums': 'Masquer les albums',
	'row.select': 'Sélectionner {title}',
	'row.explicit': 'Explicite',
	'row.loading': 'Chargement des pistes',
	'row.loadFailed': "La liste n'a pas pu être chargée.",
	'row.noTracks': 'Aucune piste à afficher.',
	'row.noAlbums': 'Aucun album à afficher.',
	'row.disc': 'Disque {number}',

	'selection.count': {
		one: '{count} sélectionné',
		other: '{count} sélectionnés'
	},
	'selection.download': 'Télécharger la sélection',
	'selection.clear': 'Vider la sélection',
	'selection.selectAll': 'Tout sélectionner',
	'selection.deselectAll': 'Tout désélectionner',

	'queue.added': {
		one: '{count} élément ajouté à la file.',
		other: '{count} éléments ajoutés à la file.'
	},
	'queue.requeued': {
		one: '{count} élément remis dans la file.',
		other: '{count} éléments remis dans la file.'
	},
	'queue.duplicates': {
		one: '{count} élément était déjà dans la file.',
		other: '{count} éléments étaient déjà dans la file.'
	},
	'import.button': 'Importer une liste',
	'import.hint':
		"Un fichier texte avec une adresse Qobuz par ligne. Les lignes qui commencent par # sont ignorées.",
	'import.done':
		'Import : {added} ajoutés, {duplicates} déjà dans la file, {ignored} lignes ignorées.',
	'import.empty': "Le fichier ne contient aucune adresse.",
	'import.tooBig': 'Le fichier est trop gros (16 Mo au plus).',
	'queue.invalid': "Une adresse n'a pas été comprise.",
	'queue.failed': 'La file est injoignable.',

	// ─── Downloads ───
	'downloads.title': 'Téléchargements',
	'downloads.empty.title': 'La file est vide',
	'downloads.empty.text':
		'Ce que vous téléchargez apparaît ici. Vous pouvez fermer cette page : la file continue sur le serveur.',
	'downloads.empty.action': 'Chercher de la musique',
	'downloads.halted.storage_full':
		"La file s'est arrêtée : le disque ne peut plus recevoir de fichiers (plein, quota atteint ou en lecture seule). Ce qui attend est conservé. Faites de la place, puis reprenez.",
	'downloads.halted.signed_out':
		"Déconnecté de Qobuz. Rien n'a échoué : la file est conservée et repart toute seule quand vous vous reconnectez, avec ce compte ou un autre.",
	'downloads.halted.subscription_lapsed':
		"La file s'est arrêtée : Qobuz ne donne plus de fichiers complets à ce compte, ce qui veut en général dire que l'abonnement est terminé (un compte gratuit n'a que des extraits de 30 secondes). Rien n'a échoué et ce qui attend est conservé. Connectez-vous avec un autre compte et elle repart toute seule, ou appuyez sur Reprendre quand l'abonnement est de retour.",
	'downloads.halted.blocked':
		"La file s'est arrêtée : Qobuz refuse les requêtes de ce réseau, ce que reçoivent un VPN ou un serveur d'hébergement. Attendre n'y changerait rien. Rien n'a échoué et ce qui attend est conservé. Changez de réseau (ou coupez le VPN), puis reprenez.",
	'downloads.halted.paused': 'La file est en pause. Ce qui attend est conservé.',
	'downloads.resume': 'Reprendre',
	'downloads.pause': 'Mettre la file en pause',
	'downloads.now': 'En cours de téléchargement',
	'downloads.idle': 'Aucun téléchargement en cours.',
	'downloads.trackOf': 'Piste {index} sur {total}',
	'downloads.preparing': 'Préparation',
	'downloads.skipAlbum': 'Passer cet album',
	'downloads.cancel': 'Annuler cet élément',
	'downloads.queue': 'File',
	'downloads.remaining': {
		one: '{count} restant',
		other: '{count} restants'
	},
	'downloads.retryFailed': {
		one: "Relancer l'échec",
		other: 'Relancer les {count} échecs'
	},
	'downloads.clearPending': 'Vider les éléments en attente',
	'downloads.clearFinished': 'Vider les éléments terminés',
	'downloads.confirmClearPending': 'Retirer tous les éléments en attente ?',
	'downloads.confirmClearFinished': 'Retirer tous les éléments terminés ?',
	'downloads.showEarlier': {
		one: "Afficher {count} élément terminé plus ancien",
		other: 'Afficher {count} éléments terminés plus anciens'
	},
	'downloads.showAllWaiting': 'Tout afficher ({count})',
	'downloads.showMoreWaiting': {
		one: "Afficher {count} élément en attente de plus",
		other: "Afficher {count} éléments en attente de plus"
	},
	'downloads.confirm': 'Retirer',

	'status.pending': 'En attente',
	'status.running': 'Téléchargement',
	'status.completed': 'Terminé',
	'status.failed': 'Échec',
	'status.cancelled': 'Annulé',

	'item.unclassified': '{count} ignor?es (historique)',
	'item.counts': '{downloaded} téléchargées, {already_there} déjà présentes, {unavailable} indisponibles, {failed} en échec',
	'item.retry': 'Télécharger à nouveau',
	'item.retryFailures': 'Relancer ce qui a échoué',
	'item.moveUp': 'Monter',
	'item.moveDown': 'Descendre',
	'item.failures': {
		one: '{count} piste en échec',
		other: '{count} pistes en échec'
	},
	'item.showFailures': 'Afficher les pistes en échec',
	'item.hideFailures': 'Masquer les pistes en échec',
	'item.sessionExpired':
		'La session Qobuz a expiré : reconnectez-vous, puis relancez le téléchargement.',

	'log.title': 'Journal',
	'log.empty': 'Rien dans le journal pour le moment.',
	'log.export': 'Télécharger le journal',
	'log.clear': 'Vider le journal',
	'log.show': 'Afficher le journal',
	'log.hide': 'Masquer le journal',

	'log.item_started': '{label}',
	'log.checking_link': 'Vérification du lien',
	'log.invalid_url': "Ce n'est pas une adresse Qobuz : {url}",
	'log.downloading_track': 'Téléchargement de {number}. {title}',
	'log.file_exists': 'Le fichier de la piste {number} existe déjà, ignoré.',
	'log.quality_unavailable': 'Essai en {quality}',
	'log.track_not_in_quality': "La piste {number} n'est pas disponible en {quality}.",
	'log.quality_lowered':
		"Piste {number} prise en {quality} : la qualité demandée n'existe pas pour elle.",
	'log.attempt_failed': 'Tentative {attempt} sur {attempts} en {quality} échouée : {error}',
	'log.quality_failed': '{quality} a échoué après {attempts} tentatives : {error}',
	'log.track_transfer': 'Reçu en {quality}, {megabytes} Mo à {megabytes_per_second} Mo/s',
	'log.done': 'Terminé',
	'log.item_summary': '{downloaded} téléchargées, {already_there} déjà présentes, {unavailable} indisponibles, {failed} en échec',
	'log.complete': 'Terminé',
	'log.aborted': 'Annulé',
	'log.queue_drained': 'La file est terminée',
	'log.queue_restored': {
		one: 'File restaurée après un redémarrage : {waiting} élément en attente.',
		other: 'File restaurée après un redémarrage : {waiting} éléments en attente.'
	},
	'log.error': 'Erreur : {message}',
	'log.signed_out': 'Déconnecté de Qobuz : la file attend une connexion.',
	'log.queue_paused': 'La file est en pause.',
	'log.queue_resumed': 'La file reprend.',
	'log.session_expired': 'La session Qobuz a expiré. Reconnectez-vous.',
	'log.album_skipped': 'Album passé',
	'log.album_not_streamable': 'Cet album ne peut pas être diffusé.',
	'log.track_not_streamable': 'La piste {number} ne peut pas être diffusée.',
	'log.track_unavailable': 'La piste {number} est indisponible.',
	'log.track_failed': 'La piste {track_id} a échoué : {error}',
	'log.album_failed': "L'album {album_id} a échoué : {error}",
	'log.album_gone': "L'album {album_id} n'existe plus chez Qobuz : laissé de côté.",
	'log.artist_gone': "L'artiste {artist_id} n'existe plus chez Qobuz : laissé de côté.",
	'log.artist_failed': "L'artiste {artist_id} a échoué : {error}",
	'log.preview_only':
		"Qobuz n'a donné que l'extrait de 30 secondes de cette piste : ignorée. L'abonnement est-il actif ?",
	'log.subscription_lapsed':
		"Qobuz a refusé les fichiers de plusieurs pistes de suite : l'abonnement semble terminé. La file s'arrête, rien n'a échoué.",
	'log.favorites_empty': 'Aucun favori à télécharger.',
	'log.label_not_found': 'Label introuvable.',
	'log.track_not_found': 'Piste introuvable.',
	'log.album_info_unavailable': "L'album de cette piste est introuvable.",
	'log.playlist_file_written': 'Fichier de playlist écrit : {name}',
	'log.playlist_file_failed': "Le fichier de playlist n'a pas pu être écrit : {error}",
	'log.goody_found': 'Fichier bonus trouvé, téléchargement',
	'log.goody_exists': 'Fichier bonus déjà téléchargé',
	'log.goody_failed': 'Le fichier bonus a échoué : {error}',
	'log.md5_fix_failed': "La somme de contrôle n'a pas pu être corrigée : {error}",
	'log.verify_failed': 'Le fichier téléchargé est abîmé : {error}',

	// ─── Settings ───
	'settings.title': 'Réglages',
	'settings.nav': 'Sections',
	'settings.saved': 'Réglages enregistrés.',
	'settings.saveFailed': "Les réglages n'ont pas pu être enregistrés.",
	'settings.unsaved': 'Modifications non enregistrées',
	'settings.discard': 'Annuler les modifications',
	'settings.error.invalid_artwork_size':
		'Une pochette fait de 50 à 600 pixels de large, ou la taille originale.',
	'settings.error.missing_download_directory': 'Indiquez un dossier de téléchargement.',
	'settings.error.download_directory_not_absolute':
		'Le dossier de téléchargement doit être un chemin absolu.',
	'settings.error.invalid_templates':
		"Un modèle de nommage est inutilisable. Voir la section Nommage.",

	'settings.general': 'Général',
	'settings.general.language': 'Langue',
	'settings.general.language.hint': 'S\'applique à tous les appareils qui utilisent cette installation.',
	'settings.general.directory': 'Dossier de téléchargement',
	'settings.general.directory.hint':
		"Un chemin absolu sur le serveur. Dans un conteneur, un dossier du volume monté.",
	'settings.general.quality': 'Qualité',
	'settings.general.quality.hint':
		"Qobuz sert la meilleure qualité qu'une parution possède, jusqu'à celle choisie. Le journal dit ce qui a réellement été servi. Le FLAC ne se rabat jamais sur du MP3.",
	'quality.mp3': 'MP3 320 kbit/s',
	'quality.flac16': 'FLAC 16 bits, 44,1 kHz (CD)',
	'quality.flac24': "FLAC jusqu'à 24 bits, 96 kHz",
	'quality.flac24_max': "FLAC jusqu'à 24 bits, 192 kHz",
	'settings.general.duplicates': 'Quand un fichier existe déjà',
	'duplicates.skip': 'Le laisser',
	'duplicates.rename': 'Garder les deux',
	'duplicates.overwrite': 'Le remplacer',

	'settings.naming': 'Nommage',
	'settings.naming.lead':
		'Les dossiers et les fichiers sont nommés à partir de ces modèles. Un « / » dans un modèle crée un sous-dossier ; un « / » dans un titre n\'en crée jamais.',
	'settings.naming.artist': "Dossier de l'artiste",
	'settings.naming.album': "Dossier de l'album",
	'settings.naming.track': 'Fichier de la piste',
	'settings.naming.compilation_track': "Fichier de la piste d'une compilation",
	'settings.naming.playlist': 'Dossier de la playlist',
	'settings.naming.disc': 'Sous-dossier du disque',
	'settings.naming.disc.hint':
		"Pour les albums de plusieurs disques. Laissez vide pour ne pas créer de sous-dossier.",
	'settings.naming.merge_artists': 'Réunir plusieurs artistes principaux en « A, B & C »',
	'settings.naming.merge_artists_in_folders': "Aussi dans le nom du dossier de l'artiste",
	'settings.naming.preview': 'Ce que cela donne',
	'settings.naming.preview.album': "Une piste d'un album, sur le disque 2",
	'settings.naming.preview.compilation': "Une piste d'une compilation",
	'settings.naming.preview.playlist': "Une piste d'une playlist",
	'settings.naming.variables': 'Variables',
	'settings.naming.variables.hint': 'Sélectionnez un champ, puis une variable pour l\'insérer.',
	'settings.naming.group.track': 'Piste',
	'settings.naming.group.album': 'Album',
	'settings.naming.group.playlist': 'Playlist',
	'issue.empty': 'Ce modèle ne peut pas être vide.',
	'issue.rooted':
		'Ce modèle commence à la racine d\'un disque : il sortirait du dossier de téléchargement.',
	'issue.parent': 'Ce modèle sort de son dossier avec « .. ».',
	'issue.illegal_characters': 'Ces caractères sont remplacés dans les noms : {detail}',
	'issue.unknown_variable': 'Inconnue ou indisponible ici : {detail}',

	'settings.tags': 'Balises',
	'settings.tags.lead':
		"Ce qui est écrit dans chaque fichier. Une balise sans valeur est omise, jamais écrite vide.",
	'tag.title': 'Titre',
	'tag.artist': 'Artiste',
	'tag.album': 'Album',
	'tag.album_artist': "Artiste de l'album",
	'tag.track_number': 'Numéro de piste',
	'tag.total_tracks': 'Nombre de pistes',
	'tag.disc_number': 'Numéro de disque',
	'tag.total_discs': 'Nombre de disques',
	'tag.genre': 'Genre',
	'tag.year': 'Année',
	'tag.release_date': 'Date de parution',
	'tag.composer': 'Compositeur',
	'tag.copyright': 'Copyright',
	'tag.label': 'Label',
	'tag.isrc': 'ISRC',
	'tag.upc': 'Code-barres (UPC)',
	'tag.release_type': 'Type de parution',
	'tag.explicit': 'Avertissement parental',
	'tag.cover': 'Pochette intégrée',
	'tag.url': 'Adresse Qobuz',
	'tag.comment': 'Commentaire',
	'tag.comment_text': 'Texte du commentaire',
	'tag.comment_text.hint': "Vide : la description de l'album, quand Qobuz en donne une.",
	'settings.tags.markers': 'Avertissement parental dans les titres',
	'settings.tags.explicit_marker': 'Signaler les titres explicites',
	'settings.tags.clean_marker': 'Signaler les versions épurées',
	'settings.tags.marker.text': 'Texte',
	'settings.tags.marker.position': 'Position',
	'marker.prefix': 'Avant le titre',
	'marker.suffix': 'Après le titre',

	'settings.artwork': 'Pochettes',
	'settings.artwork.embedded': 'Pochette dans les fichiers',
	'settings.artwork.saved': "Pochette dans le dossier de l'album",
	'settings.artwork.save_to_disk': "Enregistrer Cover.jpg dans le dossier de l'album",
	'artwork.original': 'Taille originale',
	'artwork.pixels': '{pixels} px',
	'artwork.hint':
		"De 50 à 600 pixels de large, ou l'original tel que le label l'a fourni quand Qobuz le propose.",

	'settings.advanced': 'Avancé',
	'settings.advanced.streamable_check': 'Ignorer ce que Qobuz dit ne pas pouvoir être diffusé',
	'settings.advanced.verify_integrity': 'Vérifier chaque fichier FLAC après le téléchargement',
	'settings.advanced.verify_integrity.hint':
		"Le fichier est entièrement décodé. Un téléchargement abîmé est repris, puis essayé dans une qualité inférieure.",
	'settings.advanced.fix_md5': 'Écrire la somme de contrôle manquante des fichiers FLAC',
	'settings.advanced.fix_md5.hint':
		"Les fichiers de Qobuz n'en portent souvent pas, ce que signalent les lecteurs qui vérifient l'audio. Rien n'est ré-encodé.",
	'settings.advanced.download_goodies': 'Télécharger les livrets et les fichiers bonus',
	'settings.advanced.playlist_positions': 'Numéroter les pistes selon leur place dans la playlist',
	'settings.advanced.playlist_file': 'Écrire un fichier .m3u8 pour chaque playlist',
	'settings.advanced.parallel_tracks': "Pistes d'un album téléchargées en même temps",
	'settings.advanced.parallel_tracks.hint':
		"Qobuz sert chaque fichier à une vitesse modeste : plusieurs à la fois terminent une grande bibliothèque bien plus tôt. Baissez-le si Qobuz se met à refuser des requêtes.",
	'settings.advanced.log_detail': 'Niveau de détail du journal',
	'log_detail.errors': 'Erreurs seulement',
	'log_detail.normal': 'Normal',
	'log_detail.detailed': 'Détaillé',

	'settings.rate': 'Anti rate-limit',
	'settings.rate.lead':
		"Qobuz ne publie pas combien de requêtes il accepte, et aucune limite n'a été mesurée ici. Attendre entre les requêtes, comme le ferait une personne qui navigue, est la meilleure protection d'une longue file contre un ralentissement ou un refus. Chaque attente est tirée au hasard entre les deux valeurs données.",
	'settings.rate.profiles': 'Points de départ',
	'settings.rate.profile.light': 'Léger',
	'settings.rate.profile.light.scope': 'Quelques albums',
	'settings.rate.profile.careful': 'Prudent',
	'settings.rate.profile.careful.scope': 'Des centaines de liens',
	'settings.rate.profile.patient': 'Patient',
	'settings.rate.profile.patient.scope': 'Des milliers de liens',
	'settings.rate.profile.figures': 'Pause tous les {albums} albums, {from} à {to} min',
	'settings.rate.profiles.hint':
		'Chacun remplit les valeurs ci-dessous et le nombre de pistes téléchargées en même temps. Ce sont des estimations prudentes, pas des limites mesurées : si Qobuz ralentit encore, passez au suivant.',
	'settings.rate.custom': 'Valeurs personnalisées. Un point de départ ci-dessus les remplace toutes.',
	'settings.rate.waits': 'Petites attentes',
	'settings.rate.tracks': 'Avant chaque piste',
	'settings.rate.tracks.hint':
		"Une attente avant de demander une piste. Une piste déjà sur le disque n'attend pas.",
	'settings.rate.albums': 'Entre deux albums',
	'settings.rate.albums.hint':
		"Entre deux éléments de la file, et entre deux albums d'un artiste ou d'un label. Après un élément dont tout était déjà téléchargé, seule la plus courte valeur est attendue.",
	'settings.rate.break': 'Longue pause',
	'settings.rate.break.lead':
		"Dès que l'une de ces conditions est atteinte depuis la dernière pause, la file se repose un moment, comme quelqu'un qui quitte l'ordinateur, puis le compte repart de zéro. La pause tombe entre deux albums, jamais au milieu de l'un. Une condition désactivée n'est pas utilisée.",
	'settings.rate.break.tracks': 'Pistes téléchargées',
	'settings.rate.break.tracks.hint': "Fichiers écrits. Une piste déjà sur le disque ne compte pas.",
	'settings.rate.break.albums': 'Albums téléchargés',
	'settings.rate.break.albums.hint': 'Un album compte dès son premier fichier écrit.',
	'settings.rate.break.megabytes': 'Données téléchargées',
	'settings.rate.break.megabytes.hint': 'En mégaoctets, un mégaoctet valant un million d\'octets. 1000 font environ 1 Go.',
	'settings.rate.unit.tracks': 'pistes',
	'settings.rate.unit.albums': 'albums',
	'settings.rate.unit.megabytes': 'Mo',
	'settings.rate.breakLength': "Durée d'une pause",
	'settings.rate.breakLength.hint': 'Tirée au hasard à chaque fois.',
	'settings.rate.sum.albums': { one: '{count} album', other: '{count} albums' },
	'settings.rate.sum.tracks': { one: '{count} piste', other: '{count} pistes' },
	'settings.rate.sum.megabytes': '{size} Mo',
	'settings.rate.sum.gigabytes': '{size} Go',
	'settings.rate.sum.or': ' ou ',
	'settings.rate.sum.some': 'Une pause de {from} à {to} min est prise après {conditions}, selon ce qui arrive en premier.',
	'settings.rate.sum.none': "Pas de longue pause : seules les petites attentes et l'attente après un refus s'appliquent.",
	'settings.rate.limits': 'Vitesse et volume',
	'settings.rate.speed.label': 'Vitesse maximale, en Mo/s',
	'settings.rate.speed.hint':
		"Ce que reçoivent ensemble toutes les pistes téléchargées en même temps, un mégaoctet valant un million d'octets. 0 veut dire sans limite. Une vitesse plus basse évite aussi qu'une connexion rapide ne vide un serveur par rafales.",
	'settings.rate.daily.usage': '{used} Go utilisés sur {limit} Go ces dernières 24 heures.',
	'settings.rate.daily.usageUnlimited': '{used} Go utilisés ces dernières 24 heures.',
	'settings.rate.daily.reset': 'Le quota commence à se libérer le {time}.',
	'settings.rate.daily.usageError': 'Le compteur est temporairement indisponible.',
	'settings.rate.hourly.label': 'Pistes par heure',
	'settings.rate.hourly.hint': 'Compte les téléchargements lancés durant la dernière heure. 0 désactive cette limite.',
	'settings.rate.daily.label': 'Maximum écrit en 24 heures, en Go',
	'settings.rate.daily.hint':
		"En gigaoctets, un gigaoctet valant un milliard d'octets. Quand les téléchargements des dernières 24 heures l'atteignent, la file attend qu'assez de ce temps soit passé, puis repart toute seule. 0 veut dire sans limite.",
	'settings.rate.quiet': 'Heures calmes',
	'settings.rate.quiet.switch': 'Ne rien télécharger pendant ces heures',
	'settings.rate.quiet.hint':
		"La file attend la fin de ces heures, puis repart toute seule. Une piste déjà en cours est terminée d'abord.",
	'settings.rate.quiet.from': 'De',
	'settings.rate.quiet.to': "Jusqu'à",
	'settings.rate.quiet.zone':
		"Heures du fuseau horaire de ce navigateur, UTC{offset}. Après un changement d'heure (été ou hiver), enregistrez de nouveau les réglages.",
	'settings.rate.refused': 'Quand Qobuz refuse',
	'settings.rate.cooldown': 'Attente après « trop de requêtes », en secondes',
	'settings.rate.cooldown.hint':
		"Quand Qobuz répond qu'il a reçu trop de requêtes, l'élément retourne dans la file, qui attend ce temps puis réessaie toute seule. L'attente double à chaque nouvelle occurrence, jusqu'à 64 fois sa valeur, et jamais plus d'une heure.",
	'settings.rate.parallel':
		"Pour une longue file, baissez aussi « Pistes d'un album téléchargées en même temps » (Avancé) à 1 ou 2 : c'est le réglage qui change le plus le nombre de requêtes reçues par Qobuz chaque minute.",
	'settings.error.invalid_rate_limit':
		'Une attente va de sa plus courte à sa plus longue valeur, et dure une heure au plus.',
	'delay.from': 'De',
	'delay.to': 'À',
	'delay.unit.seconds': 'secondes',
	'delay.unit.minutes': 'minutes',
	'delay.reversed': 'La première valeur ne peut pas dépasser la seconde.',
	'eta.label': 'Temps restant :',
	'eta.about': 'environ {time}',
	'eta.range': 'entre {low} et {high}',
	'eta.done': 'fini vers {time}',
	'eta.rough': "approximatif : peu d'albums pour l'instant",
	'eta.how': 'Comment c\'est calculé',
	'eta.basis':
		"Appris sur les {albums} derniers albums terminés : {seconds} s par piste, {tracks} pistes par album, {breaks}. Les albums de dix pistes et ceux de cinq cents ne se distinguent qu'une fois lancés : les albums en attente sont donc tirés au hasard parmi ceux déjà faits, et la file est rejouée de nombreuses fois comme le worker la parcourra. Le chiffre est la moyenne de ces essais, et la fourchette est l'endroit où huit sur dix tombent ; elle se resserre quand plus d'albums attendent. Les attentes et pauses des réglages sont comptées ; un refus de Qobuz, une pause ou une déconnexion ne le sont pas.",
	'eta.breaks': {
		one: '{count} longue pause prévue',
		other: '{count} longues pauses prévues'
	},
	'eta.uncounted': {
		one: "{count} élément en attente n'est pas compté : sa taille ne peut pas être devinée (une discographie, une playlist…).",
		other: '{count} éléments en attente ne sont pas comptés : leur taille ne peut pas être devinée (discographies, playlists…).'
	},
	'eta.lessThanMinute': "moins d'une minute",
	'eta.unit.min': 'min',
	'eta.unit.h': 'h',
	'eta.unit.d': 'j',
	'downloads.wait.between_albums': "Attente avant l'album suivant, jusqu'à {time}.",
	'downloads.wait.break': "Pause en cours, jusqu'à {time}.",
	'downloads.wait.rate_limited': 'Qobuz a demandé de ralentir. Nouvel essai à {time}.',
	'downloads.wait.hourly_limit': 'Limite horaire de pistes atteinte. Reprise à {time}.',
	'downloads.wait.daily_limit': 'La limite quotidienne est atteinte. Reprise à {time}.',
	'downloads.wait.quiet_hours': 'Heures calmes. Reprise à {time}.',
	'downloads.wait.unreachable':
		"Qobuz est injoignable. Rien n'est mis en échec : nouvel essai à {time}.",
	'settings.rate.profile.ultra': 'Ultra-patient',
	'settings.rate.profile.ultra.scope': 'Une piste à la fois',
	'settings.rate.profile.ultra.figures': 'Après 80 pistes en 24 heures, 30 min de pause après chaque piste.',
	'downloads.wait.ultra_patient': 'Mode ultra-patient. Prochaine piste à {time}.',
	'log.ultra_patient_wait': 'Mode ultra-patient. Attente de {seconds} s avant la prochaine piste.',
	'log.resumeAt': 'Reprise prévue le {time}.',
	'log.rate_limited': 'Qobuz a demandé de ralentir : attente de {seconds} s, puis nouvel essai.',
	'log.qobuz_unreachable':
		"{error}. Rien n'est mis en échec : nouvel essai dans {seconds} s.",
	'log.hourly_limit_reached': 'Limite horaire de pistes atteinte. Attente de {seconds} s.',
	'log.daily_limit_reached':
		"La limite quotidienne est atteinte : attente de {seconds} s, le temps qu'assez de la journée passe.",
	'log.quiet_hours_started': 'Heures calmes : rien n\u2019est téléchargé pendant {seconds} s.',
	'log.break_started': 'Pause de {seconds} s. Seuil atteint pour {condition}.',
	'log.break_condition.tracks': 'le nombre de pistes',
	'log.break_condition.albums': 'le nombre d’albums',
	'log.break_condition.volume': 'le volume téléchargé',
	'log.break_condition.limit': 'les téléchargements',
	'log.between_albums': "Attente de {seconds} s avant l'album suivant.",

	'settings.security': 'Accès',
	'settings.security.lead':
		"Un mot de passe réserve l'interface, et le compte Qobuz qui y est lié, à ceux qui le connaissent.",
	'settings.security.none':
		"Aucun mot de passe n'est défini. Toute personne qui peut joindre ce serveur peut utiliser le compte Qobuz lié.",
	'settings.security.set': "L'interface est protégée par un mot de passe.",
	'settings.security.managed':
		"Le mot de passe est défini par la variable d'environnement ACCESS_PASSWORD et ne peut pas être modifié ici.",
	'settings.security.current': 'Mot de passe actuel',
	'settings.security.new': 'Nouveau mot de passe',
	'settings.security.confirm': 'Nouveau mot de passe, encore',
	'settings.security.minimum': 'Au moins 8 caractères.',
	'settings.security.mismatch': 'Les deux mots de passe diffèrent.',
	'settings.security.setAction': 'Définir le mot de passe',
	'settings.security.changeAction': 'Changer le mot de passe',
	'settings.security.removeAction': 'Retirer le mot de passe',
	'settings.security.changed':
		'Mot de passe changé. Les autres appareils devront se déverrouiller à nouveau.',
	'settings.security.removed': 'Mot de passe retiré.',
	'settings.security.tooShort': 'Le mot de passe doit comporter au moins 8 caractères.',
	'settings.security.wrongCurrent': 'Le mot de passe actuel est incorrect.',
	'settings.security.lockNow': 'Verrouiller cet appareil maintenant',

	'settings.account': 'Compte Qobuz',
	'settings.account.none': 'Non connecté.',
	'settings.account.plan': 'Abonnement : {plan}',
	'settings.account.signOut': 'Se déconnecter de Qobuz',
	'settings.account.signedOut': 'Déconnecté de Qobuz.',

	'settings.diagnostics': 'Vérifications',
	'settings.diagnostics.lead': "Cherche ce qui empêcherait un téléchargement d'aboutir.",
	'settings.diagnostics.run': 'Lancer les vérifications',
	'settings.diagnostics.running': 'Vérification en cours',
	'check.download_folder': 'Dossier de téléchargement',
	'check.config_folder': 'Dossier de configuration',
	'check.session': 'Session Qobuz',
	'check.credentials': 'Identifiants du lecteur web',
	'check.writable': 'Accessible en écriture',
	'check.not_writable': 'Non accessible en écriture',
	'check.valid': 'Valide',
	'check.rejected': 'Refusée par Qobuz : reconnectez-vous',
	'check.unreachable': 'Qobuz est injoignable',
	'check.not_signed_in': 'Non connecté',
	'check.accepted': 'Acceptés par Qobuz',
	'check.refused': 'Refusés par Qobuz',
	'check.unknown': 'Non vérifié'
};
