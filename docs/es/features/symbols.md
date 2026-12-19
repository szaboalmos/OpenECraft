# Símbolos y bibliotecas

Las bibliotecas de símbolos integradas (IEC, NFPA / JIC, GB, GOST, JIS, CH, técnica de fluidos, P&ID, unifilar) y el editor de símbolos para símbolos propios.

## Biblioteca de símbolos IEC 60617

**Biblioteca de símbolos IEC 60617** (~330 símbolos): bobinas de relé (CA, de
enclavamiento, polarizadas, temporizadores, interruptores horarios, contadores, relés de
sobretensión / subtensión), contactos NA/NC/conmutados (adelantados / retardados, de
paso, con retardo a la conexión / a la desconexión), pulsadores e interruptores de
tirador, de llave, de pedal y selectores con retorno por muelle o con enclavamiento y
diagramas de posiciones, paradas de emergencia con rearme por giro / tirón / llave,
interruptores de leva / de rodillo / de presión / de caudal / de nivel / bimetálicos,
sensores inductivos, capacitivos, magnéticos y fotoeléctricos, fusibles (NH),
interruptores con fusibles y seccionadores con fusibles, seccionadores e
interruptores-seccionadores, interruptores automáticos, diferenciales, guardamotores,
relés de sobrecarga, motores y ventiladores CA / CC / EC, lámparas de señalización,
luminarias (L, N, PE), balizas, sirenas, aparatos de medida indicadores, registradores e
integradores, transformadores de corriente, transformadores monofásicos y trifásicos
(grupos de conexión) y autotransformadores, rectificadores y convertidores, bornes,
entradas/salidas de PLC, potenciales, puntos de interrupción, y electrónica:
resistencias, condensadores (también polarizados), diodos, diodos Zener y fotodiodos,
LED, transistores NPN / PNP, MOSFET de canal N, tiristor, triac, termistor NTC,
fotorresistencia, optoacoplador y puente rectificador.

## Símbolos de plano de instalación

**Símbolos de plano de instalación** (IEC 60617-11): interruptores unipolares,
conmutadores, interruptores de cruce, dobles y de persiana, regulador de luz, pulsador,
punto de luz, aplique, luminaria empotrada, foco, luminarias fluorescente y de
emergencia, tomas con tierra (simple, doble, triple, con interruptor, protegida contra
salpicaduras, CEE trifásica), caja de derivación, caja de conexión de aparato, tomas de
datos y de antena, elemento calefactor, termostato de ambiente, motor, ventilador,
interfono de puerta, timbre, detector de humo, detector de movimiento, contacto de
ventana o puerta y cuadro de distribución, cada uno con un punto de conexión para el
cable arriba. Las páginas de plano de instalación dibujan un dispositivo con el símbolo de
plano de su artículo (*Símbolo de plano* en los datos de montaje del artículo, comando
`set_plan_symbol`, lista `plan_symbols`) o con el de su tipo.

## Editor de símbolos y bibliotecas

Además de los símbolos IEC hay símbolos NFPA / JIC
(30: bobinas, bobinas de temporizador, contactos, contactos temporizados y de
sobrecarga, contactos principales, pulsadores, parada de emergencia, selector,
interruptores de pedal, de final de carrera, de flotador, de presión, de temperatura, de
caudal y de proximidad, interruptores automáticos, seccionadores, fusibles, pilotos,
bocinas, solenoides, transformadores de mando, motores), símbolos de técnica de fluidos
(ISO 1219: bombas, compresor, motor hidráulico, cilindros de simple y de doble efecto,
válvulas 3/2, 4/2 y 5/2, válvulas antirretorno, limitadoras, de bola y reguladoras de
caudal, regulador de presión, unidad de mantenimiento, filtro, acumulador, refrigerador,
manómetro, depósito, silenciador), símbolos unifilares / de vista general (referencias
cruzadas al dispositivo, no forman parte de la lista de redes) y cajas negras / cajas de
PLC. Los juegos nacionales para China (GB), Rusia y la CEI (GOST) y Japón (JIS) llevan
las letras de dispositivo de GB/T 7159 (`KM`, `KA`,
`QF`, `SB`, `HL` …), GOST 2.710 (`KM`, `KK`, `QF`, `SB`, `HL` …) y JIS C 0401
(`MC`, `MCCB`, `PBS`, `PL`, `THR` …), de modo que los dispositivos colocados se numeran
`-KM1`, `-MCCB1`; se dibujan como los símbolos IEC, que GB/T 4728 y JIS C 0617 adoptan
(las proporciones ESKD de los dibujos GOST no se reproducen). El juego suizo (CH) dibuja
el borne, los bornes PE y N y la borna con cuatro puntos de conexión con un contorno
cuadrado en lugar del círculo; conservan la letra `X` y funcionan como los bornes IEC en
las regletas de bornes, la numeración y los informes. Los símbolos propios se
dibujan en el editor de símbolos (líneas, rectángulos, círculos, textos, campos de
identificador / etiqueta, puntos de conexión en la rejilla de 4 mm, función como función
principal, contacto, borne, punto de PLC), o se copian de un símbolo integrado; se
guardan en el proyecto y se intercambian como archivos de biblioteca.
**Editar símbolo** en el menú contextual de un símbolo colocado o, para el seleccionado,
en *Datos maestros › Símbolos* abre el editor de
símbolos en su definición; un cambio en él vale para cada colocación del símbolo en el
proyecto.
Un símbolo integrado se cambia en una copia: **Copiar el símbolo al proyecto y editarlo** en el menú contextual lo copia en los
símbolos del proyecto, dibuja los símbolos seleccionados con la copia y la abre en el editor de símbolos
(`copy_symbol_to_project`); conservan la definición de función del símbolo integrado, de modo que las comprobaciones, los informes y
la simulación los tratan como antes.
**Desde imagen…** hace un símbolo de una imagen (PNG, JPEG) o de un dibujo SVG, con el
nombre del archivo: una imagen se convierte en una imagen de 40 mm de ancho según su
relación de aspecto, un dibujo SVG en sus líneas, formas y textos; la esquina superior
izquierda es el punto de inserción, y los puntos de conexión se colocan después encima.
El comando `create_symbol_from_image` hace lo mismo con un tamaño propio y puntos de
conexión con nombre (`pins` como `VIN:0,8;GND:40,8`, en mm desde la esquina superior
izquierda, y hacia abajo, en la rejilla de 4 mm, cada uno con un nombre y un punto
propios); su respuesta indica lo que aún le falta al símbolo. Las formas rellenas de un
dibujo solo siguen rellenas si son negras o casi negras; las más claras se convierten en
contornos. Un archivo de imagen puede ocupar hasta 4 MiB.
Un elemento seleccionado muestra **tiradores** como las formas de una página: las
esquinas y los puntos medios de los bordes de los rectángulos, las esquinas de las
imágenes (se conserva la relación de aspecto), los extremos y vértices de líneas y
polilíneas, cuatro puntos de un círculo para su radio. Su **tirador de giro** redondo lo
gira en pasos de 15° (1° manteniendo Alt): los gráficos y las imágenes alrededor de su
centro, los textos, campos y bloques de atributos alrededor de su posición. El ancho y el
alto de rectángulos e imágenes y la longitud de las líneas se escriben en sus
propiedades.
Una **imagen del artículo** (herramienta *Imagen del artículo*, dos esquinas de su área)
reserva el sitio de la foto de producto de un artículo del equipo, como un campo el de un
texto: la imagen de su artículo principal, del artículo en una posición de su lista de
artículos o del artículo de la función. La imagen llena tanto del área como permite su
relación de aspecto, centrada y derecha, de modo que un solo símbolo muestra cualquier
artículo en una página de vista general, de red o de bus; un artículo sin imagen muestra
la imagen de sustitución elegida, o nada. Se dibuja en la página y en las exportaciones
PDF y SVG (una exportación DXF contiene su marco) y sigue al instante una nueva imagen
del artículo.
Un símbolo colocado de la biblioteca (uno propio o un símbolo de EPLAN importado) se
puede dibujar más grande o más pequeño: **Escala** en sus propiedades (o `update_symbol`
con `scale`, de 0,1 a 10) escala sus gráficos y sus puntos de conexión, mientras que sus
textos conservan su tamaño, para que los símbolos importados encajen en el dibujo; los
hilos de sus puntos de conexión siguen.
Un símbolo colocado se puede **sustituir** por otro símbolo de la biblioteca:
**Reemplazar símbolo…** en el menú contextual de los símbolos seleccionados, o el botón
junto al nombre en sus propiedades, abre un selector con una vista previa de cada símbolo
que encaja, primero los de la misma categoría y, salvo que se desactive, los que tienen
tantos puntos de conexión; una búsqueda con `*` y `?` lo acota, un doble clic o Intro
reemplaza, todos los símbolos seleccionados en un solo paso de deshacer
(`update_symbol` con `symbol`, `list_symbol_replacements` enumera los símbolos que
encajan). Su identificador del equipo, su designación (dirección de PLC, número de borne), su texto
de función, las designaciones de sus puntos de conexión, las propiedades colocadas y los
artículos se mantienen, y los hilos de sus puntos de conexión siguen a los del nuevo
símbolo en su orden. Un símbolo de la biblioteca toma la escala del anterior, salvo que
su clave indique otra (`user:x@0.5`). Los puntos de conexión que el nuevo símbolo no
tiene dejan sus hilos abiertos; una definición de función que no encaja con el nuevo
símbolo se elimina. Los potenciales, puntos de interrupción, nodos de conexión y
gráficos solo se intercambian con símbolos de su propio tipo, ya que su designación
nombra la red; las cajas de dispositivo y los símbolos cuyo propio símbolo de biblioteca
falta no se intercambian.
El valor de una fila de un bloque de atributos puede calcularse: una **propiedad de
bloque** del proyecto tiene un formato. **Formato…** (en la fila del bloque de atributos,
en la **Base de propiedades** o en la cinta) lo edita como texto o, en la pestaña
**Elementos**, como lista de sus partes y variables: cada fila tiene su campo, un selector
de propiedad para una propiedad y botones para moverla o eliminarla; **Añadir propiedad**
añade una propiedad como parte nueva, y **Añadir** ofrece textos, funciones,
condiciones, un **Texto separador** (en un join) y variables. Los errores y los pasos
estimados se muestran con cada cambio; un guardado es un solo paso de deshacer.
