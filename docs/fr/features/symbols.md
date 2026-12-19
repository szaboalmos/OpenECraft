# Symboles et bibliothèques

Les bibliothèques de symboles intégrées (IEC, NFPA / JIC, GB, GOST, JIS, CH, fluidique, P&ID, unifilaire) et l'éditeur de symboles pour les symboles personnels.

## Bibliothèque de symboles IEC 60617

**Bibliothèque de symboles IEC 60617** (~330 symboles) : bobines de relais (AC, à
accrochage, polarisées, temporisations, interrupteurs horaires, compteurs, relais à
maximum / minimum de tension), contacts NO/NF/inverseurs (avancés / retardés, de passage,
temporisés à la fermeture / à l'ouverture), boutons-poussoirs, boutons à tirer,
interrupteurs à clé, à pédale et sélecteurs à rappel par ressort ou à accrochage et
diagrammes de positions, arrêts d'urgence à réarmement par rotation / traction / clé,
interrupteurs à came / à galet / de pression / de débit / de niveau / à bilame, capteurs
inductifs, capacitifs, magnétiques et photoélectriques, fusibles (BT HPC),
interrupteurs-fusibles et sectionneurs-fusibles, sectionneurs et
interrupteurs-sectionneurs, disjoncteurs, DDR, disjoncteurs-moteurs, relais de surcharge,
moteurs et ventilateurs AC / DC / EC, voyants de signalisation, luminaires (L, N, PE),
balises, sirènes, appareils de mesure indicateurs, enregistreurs et intégrateurs,
transformateurs de courant, transformateurs monophasés et triphasés (couplages) et
autotransformateurs, redresseurs et convertisseurs, bornes, entrées/sorties API,
potentiels, points d'interruption, et électronique : résistances, condensateurs (aussi
polarisés), diodes, diodes Zener et photodiodes, LED, transistors NPN / PNP, MOSFET à
canal N, thyristor, triac, thermistance CTN, photorésistance, optocoupleur et pont
redresseur.

## Symboles de plan d'installation

**Symboles de plan d'installation** (IEC 60617-11) : interrupteurs unipolaires,
va-et-vient, permutateurs, double allumage et de volet, variateur, bouton-poussoir, sortie
d'éclairage, applique, encastré lumineux, projecteur, luminaires fluorescent et de
secours, prises avec PE (simple, double, triple, avec interrupteur, étanche aux
projections, CEE triphasée), boîte de dérivation, boîte de raccordement d'appareil, prises
de données et d'antenne, élément chauffant, thermostat d'ambiance, moteur, ventilateur,
interphone de porte, sonnerie, détecteur de fumée, détecteur de mouvement, contact de
fenêtre ou de porte et tableau de distribution, chacun avec un point de connexion pour le
câble en haut. Les pages de plan d'installation dessinent un appareil avec le symbole de
plan de son article (*Symbole de plan* dans les données de montage de l'article, commande
`set_plan_symbol`, liste `plan_symbols`) ou celui de son type.

## Éditeur de symboles et bibliothèques

Outre les symboles IEC, il existe des symboles NFPA / JIC
(30 : bobines, bobines de temporisation, contacts, contacts temporisés et de surcharge,
contacts principaux, boutons-poussoirs, arrêt d'urgence, sélecteur, interrupteurs à
pédale, de fin de course, à flotteur, de pression, de température, de débit et de
proximité, disjoncteurs, sectionneurs, fusibles, voyants, avertisseurs, électrovannes,
transformateurs de commande, moteurs), des symboles fluidiques (ISO 1219 : pompes,
compresseur, moteur hydraulique, vérins à simple et double effet, distributeurs 3/2, 4/2
et 5/2, clapets anti-retour, limiteurs de pression, vannes à boisseau sphérique et
régulateurs de débit, régulateur de pression, unité de conditionnement, filtre,
accumulateur, refroidisseur, manomètre, réservoir, silencieux), des symboles unifilaires
/ de vue d'ensemble (renvois vers l'appareil, hors de la liste des réseaux) et des boîtes
noires / boîtes API. Des jeux nationaux pour la Chine (GB), la Russie et la CEI (GOST) et
le Japon (JIS) portent les lettres d'appareil de GB/T 7159 (`KM`, `KA`,
`QF`, `SB`, `HL` …), GOST 2.710 (`KM`, `KK`, `QF`, `SB`, `HL` …) et JIS C 0401
(`MC`, `MCCB`, `PBS`, `PL`, `THR` …), de sorte que les appareils placés sont numérotés
`-KM1`, `-MCCB1` ; ils sont dessinés comme les symboles IEC, que GB/T 4728 et JIS C 0617
adoptent (les proportions ESKD des dessins GOST ne sont pas reproduites). Le jeu suisse
(CH) dessine la borne, les bornes PE et N et la borne à quatre points de raccordement
avec un contour carré au lieu du cercle ; elles gardent la lettre `X` et se comportent
comme les bornes IEC dans les borniers, la numérotation et les rapports. Les symboles
personnels se dessinent dans l'éditeur de symboles (lignes, rectangles, cercles, textes,
champs de repère / d'étiquette, points de connexion sur la grille de 4 mm, fonction telle
que fonction principale, contact, borne, point API), ou se copient à partir d'un symbole
intégré ; ils sont enregistrés dans le projet et échangés sous forme de fichiers de
bibliothèque.
**Modifier le symbole** dans le menu contextuel d'un symbole placé ou, pour le symbole
sélectionné, sous *Données de base › Symboles* ouvre l'éditeur de
symboles sur sa définition ; une modification de celui-ci vaut pour chaque placement du
symbole dans le projet.
Un symbole intégré se modifie sur une copie : **Copier le symbole dans le projet et le modifier** dans le menu contextuel le copie dans les
symboles du projet, dessine les symboles sélectionnés avec la copie et l'ouvre dans l'éditeur de symboles
(`copy_symbol_to_project`) ; ils gardent la définition de fonction du symbole intégré, de sorte que les vérifications, les rapports et
la simulation les traitent comme avant.
**Depuis une image…** fait un symbole d'une image (PNG, JPEG) ou d'un dessin SVG, nommé
d'après le fichier : une image devient une image de 40 mm de large selon ses proportions,
un dessin SVG ses lignes, formes et textes ; le coin supérieur gauche est le point
d'insertion, et les points de connexion se placent ensuite dessus. La commande
`create_symbol_from_image` fait de même avec une taille propre et des points de connexion
nommés (`pins` sous la forme `VIN:0,8;GND:40,8`, en mm depuis le coin supérieur gauche, y
vers le bas, sur la grille de 4 mm, chacun avec un nom et un point qui lui sont propres) ;
sa réponse indique ce qui manque encore au symbole. Les formes remplies d'un dessin ne
restent remplies que si elles sont noires ou presque ; les plus claires deviennent des
contours. Un fichier d'image peut peser jusqu'à 4 Mio.
Un élément sélectionné montre des **poignées** comme les formes d'une page : les coins et
milieux des bords des rectangles, les coins des images (le rapport d'aspect est
conservé), les extrémités et sommets des lignes et polylignes, quatre points d'un cercle
pour son rayon. Sa **poignée de rotation** ronde le fait pivoter par pas de 15° (1° avec
Alt enfoncé) : les graphiques et images autour de leur milieu, les textes, champs et
blocs d'attributs autour de leur position. La largeur et la hauteur des rectangles et
des images et la longueur des lignes se saisissent dans ses propriétés.
Une **image de l'article** (outil *Image de l'article*, deux coins de sa zone) réserve la
place de la photo produit d'un article du matériel, comme un champ celle d'un texte :
l'image de son article principal, de l'article à une position de sa liste d'articles ou
de l'article de la fonction. L'image remplit autant de la zone que son rapport
d'aspect le permet, centrée et droite, de sorte qu'un seul symbole montre n'importe quel
article sur une page de vue d'ensemble, de réseau ou de bus ; un article sans image
montre l'image de remplacement choisie, ou rien. Elle est dessinée sur la page et dans
les exports PDF et SVG (un export DXF en contient le cadre) et suit aussitôt une
nouvelle image de l'article.
Un symbole placé de la bibliothèque (un symbole personnel ou un symbole EPLAN importé)
peut être dessiné plus grand ou plus petit : **Échelle** dans ses propriétés (ou
`update_symbol` avec `scale`, 0,1 à 10) met à l'échelle ses graphiques et ses points de
connexion, tandis que ses textes gardent leur taille, afin que les symboles importés
s'accordent au dessin ; les fils à ses points de connexion suivent.
Un symbole placé peut être **remplacé** par un autre symbole de la bibliothèque :
**Remplacer le symbole…** dans le menu contextuel des symboles sélectionnés, ou le bouton
à côté du nom dans leurs propriétés, ouvre un sélecteur avec un aperçu de chaque symbole
qui convient, ceux de la même catégorie en premier et, sauf désactivation, ceux ayant
autant de points de connexion ; une recherche avec `*` et `?` le restreint, un double-clic
ou Entrée remplace, tous les symboles sélectionnés en une seule étape d'annulation
(`update_symbol` avec `symbol`, `list_symbol_replacements` liste les symboles qui
conviennent). Son repère d'appareil, sa désignation (adresse API, numéro de borne), son texte de
fonction, les désignations de ses points de connexion, les propriétés placées et les
articles restent, et les fils à ses points de connexion suivent ceux du nouveau symbole
dans leur ordre. Un symbole de la bibliothèque prend l'échelle de l'ancien, sauf si sa
clé en donne une autre (`user:x@0.5`). Les points de connexion que le nouveau symbole
n'a pas laissent leurs fils ouverts ; une définition de fonction qui ne convient pas au
nouveau symbole est supprimée. Les potentiels, points d'interruption, jonctions et
graphiques ne sont échangés qu'avec des symboles de leur propre type, car leur
désignation nomme le réseau ; les boîtes d'appareil et les symboles dont le propre
symbole de bibliothèque manque ne sont pas échangés.
La valeur d'une ligne d'un bloc d'attributs peut être calculée : une **propriété de bloc**
du projet a un format. **Format…** (dans la ligne du bloc d'attributs, dans la **Base de
propriétés** ou dans le ruban) le modifie comme texte ou, dans l'onglet **Éléments**,
comme liste de ses parties et variables : chaque ligne a son champ, un choix de propriété
pour une propriété et des boutons pour la déplacer ou la supprimer ; **Ajouter une propriété**
ajoute une propriété comme nouvelle partie, et **Ajouter** propose textes, fonctions,
conditions, un **Texte de séparation** (dans un join) et variables. Les erreurs et les étapes
estimées s'affichent à chaque modification ; un enregistrement est une seule étape d'annulation.
