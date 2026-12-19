# Symbole und Bibliotheken

Die mitgelieferten Symbolbibliotheken (IEC, NFPA / JIC, GB, GOST, JIS, CH, Fluidtechnik, R&I, einpolig) und der Symboleditor für eigene Symbole.

## Symbolbibliothek IEC 60617

**Symbolbibliothek IEC 60617** (~330 Symbole): Relaisspulen (AC, Stromstoß, gepolt,
Zeitrelais, Zeitschaltuhren, Zähler, Über- / Unterspannungsrelais),
Schließer-/Öffner-/Wechslerkontakte (voreilend / nacheilend, Wischer, anzugs- /
abfallverzögert), Druck- / Zug- / Schlüssel- / Fuß- / Wahlschalter mit Rückstellung oder
Rastung und Schaltstellungsdiagrammen, Not-Halt mit Dreh- / Zug- / Schlüsselentriegelung,
Nocken- / Rollen- / Druck- / Strömungs- / Füllstand- / Bimetallschalter, induktive,
kapazitive, magnetische und optoelektronische Sensoren, Sicherungen (NH),
Sicherungsschalter und -trennschalter, Trennschalter und Lasttrennschalter,
Leistungsschalter, Fehlerstromschutzschalter, Motorschutzschalter, Überlastrelais, AC- /
DC- / EC-Motoren und Lüfter, Meldeleuchten, Leuchten (L, N, PE), Signalleuchten, Sirenen,
anzeigende, schreibende und zählende Messgeräte, Stromwandler,
1- und 3-phasige Transformatoren (Schaltgruppen) und Spartransformatoren, Gleichrichter
und Umrichter, Klemmen, SPS-Ein-/Ausgänge, Potenziale, Unterbrechungspunkte sowie
Elektronik: Widerstände, Kondensatoren (auch gepolt), Dioden, Z- und Fotodioden, LEDs,
NPN- / PNP-Transistoren, N-Kanal-MOSFET, Thyristor, Triac, NTC-Thermistor,
Fotowiderstand, Optokoppler und Brückengleichrichter.

## Symbole für Installationspläne

**Symbole für Installationspläne** (IEC 60617-11): Aus-, Wechsel-, Kreuz-, Serien- und
Jalousieschalter, Dimmer, Taster, Leuchtenauslass, Wandleuchte, Einbauleuchte, Strahler,
Leuchtstofflampe und Notleuchte, Steckdosen mit PE (einfach, doppelt, dreifach, mit
Schalter, spritzwassergeschützt, CEE-Drehstrom), Abzweigdose, Geräteanschlussdose, Daten-
und Antennendose, Heizelement, Raumthermostat, Motor, Lüfter, Türsprechstelle, Klingel,
Rauchwarnmelder, Bewegungsmelder, Fenster- oder Türkontakt und Verteiler, jeweils mit
einem Anschlusspunkt für das Kabel oben. Installationsplan-Seiten zeichnen ein
Betriebsmittel mit dem Plansymbol seines Artikels (*Plansymbol* in den Montagedaten des
Artikels, Befehl `set_plan_symbol`, Liste `plan_symbols`) oder dem seiner Art.

## Symboleditor und Bibliotheken

Neben den IEC-Symbolen gibt es NFPA- / JIC-Symbole
(30: Spulen, Zeitrelaisspulen, Kontakte, zeitverzögerte und Überlastkontakte,
Hauptkontakte, Taster, Not-Halt, Wahl-, Fuß-, Grenz-, Schwimmer-, Druck-,
Temperatur-, Strömungs- und Näherungsschalter, Leistungsschalter, Trennschalter,
Sicherungen, Meldeleuchten,
Hupen, Magnetspulen, Steuertransformatoren, Motoren), Fluidtechnik-Symbole (ISO 1219: Pumpen, Kompressor, Hydraulikmotor, einfach und
doppelt wirkende Zylinder, 3/2-, 4/2- und 5/2-Wegeventile, Rückschlag-, Druckbegrenzungs-,
Kugel- und Stromregelventile, Druckregler, Wartungseinheit, Filter, Speicher, Kühler,
Manometer, Behälter, Schalldämpfer), einpolige / Übersichtssymbole (Querverweise auf das
Betriebsmittel, nicht Teil
der Netzliste) und Black Boxes / SPS-Boxen. Nationale Sätze für China (GB), Russland und
die GUS (GOST) und Japan (JIS) tragen die Kennbuchstaben nach GB/T 7159 (`KM`, `KA`,
`QF`, `SB`, `HL` …), GOST 2.710 (`KM`, `KK`, `QF`, `SB`, `HL` …) und JIS C 0401
(`MC`, `MCCB`, `PBS`, `PL`, `THR` …), sodass platzierte Betriebsmittel als `-KM1`,
`-MCCB1` nummeriert werden; gezeichnet sind sie wie die IEC-Symbole, die GB/T 4728 und
JIS C 0617 übernehmen
(die ESKD-Proportionen der GOST-Zeichnungen werden nicht nachgebildet). Der Schweizer Satz
(CH) zeichnet die Klemme, die PE- und N-Klemme und die Klemme mit vier Anschlusspunkten
quadratisch statt rund; sie behalten den Kennbuchstaben `X` und verhalten sich in
Klemmenleisten, Nummerierung und Berichten wie die IEC-Klemmen. Eigene Symbole werden im Symboleditor gezeichnet
(Linien, Rechtecke, Kreise, Texte, Kennzeichen- / Beschriftungsfelder, Anschlusspunkte im
4-mm-Raster, Funktion wie Hauptfunktion, Kontakt, Klemme, SPS-Punkt) oder von einem
mitgelieferten Symbol kopiert; sie werden im Projekt gespeichert und als
Bibliotheksdateien ausgetauscht.
**Symbol bearbeiten** im Kontextmenü eines platzierten Symbols oder, für das ausgewählte,
unter *Stammdaten › Symbole* öffnet den Symboleditor mit seiner Definition: eine Änderung dort gilt für jede Platzierung des Symbols im
Projekt.
Ein eingebautes Symbol wird an einer Kopie geändert: **Symbol ins Projekt kopieren und bearbeiten** im Kontextmenü kopiert es in die
Symbole des Projekts, zeichnet die ausgewählten Symbole mit der Kopie und öffnet sie im Symboleditor
(`copy_symbol_to_project`); sie behalten die Funktionsdefinition des eingebauten Symbols, sodass Prüfungen, Auswertungen und
die Simulation sie wie zuvor behandeln.
**Aus Bild…** macht aus einem Bild (PNG, JPEG) oder einer SVG-Zeichnung ein Symbol, das
nach der Datei benannt ist: ein Bild wird zu einem Bild von 40 mm Breite in seinem
Seitenverhältnis, eine SVG-Zeichnung zu ihren Linien, Formen und Texten; die linke obere
Ecke ist der Einfügepunkt, die Anschlusspunkte werden danach darauf gesetzt. Der Befehl
`create_symbol_from_image` tut dasselbe mit einer eigenen Größe und benannten
Anschlusspunkten (`pins` als `VIN:0,8;GND:40,8`, in mm von der linken oberen Ecke, y nach
unten, im 4-mm-Raster, jeder mit eigenem Namen und eigenem Punkt); er antwortet mit dem,
was dem Symbol noch fehlt. Gefüllte Formen einer Zeichnung bleiben nur gefüllt, wenn sie
schwarz oder fast schwarz sind; hellere werden zu Umrissen. Eine Bilddatei darf bis zu
4 MiB groß sein.
Ein ausgewähltes Element zeigt **Griffe** wie die Formen einer Seite: die Ecken und
Kantenmitten von Rechtecken, die Ecken von Bildern (das Seitenverhältnis bleibt), die
Enden und Eckpunkte von Linien und Polylinien, vier Punkte eines Kreises für seinen
Radius. Sein runder **Drehgriff** dreht es in Schritten von 15° (1° mit gehaltener
Alt-Taste): Grafiken und Bilder um ihre Mitte, Texte, Felder und Attributblöcke um ihre
Position. Breite und Höhe von Rechtecken und Bildern und die Länge von Linien lassen sich
in seinen Eigenschaften eintippen.
Ein **Artikelbild** (Werkzeug *Artikelbild*, zwei Ecken seines Bereichs) hält den Platz
für das Produktbild eines Artikels des Betriebsmittels frei, wie ein Feld den eines
Textes: das Bild seines Hauptartikels, des Artikels an einer Position seiner
Artikelliste oder des Artikels der Funktion. Das Bild füllt so viel des Bereichs, wie
sein Seitenverhältnis zulässt, mittig und aufrecht, sodass ein Symbol auf einer
Übersichts-, Netzwerk- oder Busseite jeden Artikel zeigt; ein Artikel ohne Bild zeigt
das dafür gewählte Ersatzbild oder nichts. Es wird auf der Seite und in den PDF- und
SVG-Exporten gezeichnet (ein DXF-Export enthält seinen Rahmen) und folgt einem neuen
Bild des Artikels sofort.
Ein platziertes Symbol der Bibliothek (ein eigenes oder ein importiertes EPLAN-Symbol)
lässt sich größer oder kleiner zeichnen: **Maßstab** in seinen Eigenschaften (oder
`update_symbol` mit `scale`, 0,1 bis 10)
skaliert seine Grafik und seine Anschlusspunkte, während seine Texte ihre Größe behalten,
sodass importierte Symbole zur Zeichnung passen; die Leitungen an seinen Anschlusspunkten
folgen.
Ein platziertes Symbol lässt sich durch ein anderes Symbol der Bibliothek **ersetzen**:
**Symbol ersetzen…** im Kontextmenü der ausgewählten Symbole oder die Schaltfläche neben
dem Namen in ihren Eigenschaften öffnet eine Auswahl mit einer Vorschau jedes passenden
Symbols, die der gleichen Kategorie zuerst und, sofern nicht abgeschaltet, die mit gleich
vielen Anschlüssen; eine Suche mit `*` und `?` grenzt sie ein, ein Doppelklick oder die
Eingabetaste ersetzt, alle ausgewählten Symbole in einem Rückgängig-Schritt
(`update_symbol` mit `symbol`, `list_symbol_replacements` listet die passenden Symbole). Sein
Betriebsmittelkennzeichen, seine Bezeichnung (SPS-Adresse, Klemmennummer), sein
Funktionstext, seine Anschlussbezeichnungen, die platzierten Eigenschaften und die
Artikel bleiben, und die Leitungen an seinen Anschlusspunkten folgen denen des neuen
Symbols in ihrer Reihenfolge. Ein Symbol der Bibliothek übernimmt den Maßstab des
alten, sofern sein Schlüssel keinen anderen angibt (`user:x@0.5`). Anschlusspunkte, die
das neue Symbol nicht hat, lassen ihre Leitungen offen; eine Funktionsdefinition, die
nicht zum neuen Symbol passt, wird entfernt. Potenziale, Unterbrechungsstellen,
Verbindungsknoten und Grafiken werden nur mit Symbolen ihrer eigenen Art getauscht, da
ihre Bezeichnung das Netz benennt; Geräteboxen und Symbole, deren eigenes
Bibliothekssymbol fehlt, werden nicht getauscht.
Der Wert einer Zeile eines Attributblocks kann berechnet werden: Eine **Blockeigenschaft**
des Projekts hat ein Format. **Format…** (in der Zeile des Attributblocks, in der
**Eigenschaftsdatenbank** oder im Menüband) bearbeitet es als Text oder, auf der
Registerkarte **Elemente**, als Liste seiner Teile und Variablen: Jede Zeile hat ihr Feld,
eine Eigenschaftsauswahl für eine Eigenschaft und Knöpfe zum Verschieben und Löschen;
**Eigenschaft hinzufügen** fügt eine Eigenschaft als neuen Teil an, und **Hinzufügen** bietet
Texte, Funktionen, Bedingungen, einen **Trenntext** (in einem Join) und Variablen. Fehler und
die geschätzten Schritte erscheinen bei jeder Änderung; ein Speichern ist ein Rückgängig-Schritt.
