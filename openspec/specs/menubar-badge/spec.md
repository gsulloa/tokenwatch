# menubar-badge Specification

## Purpose
TBD - created by archiving change menubar-usage-badge. Update Purpose after archive.
## Requirements
### Requirement: Etiqueta de uso en la barra de menú
La aplicación SHALL poder mostrar el porcentaje de uso como **texto junto al
icono del tray** en la barra de menú de macOS, usando `TrayIcon::set_title`. El
texto de la primera línea MUST ser compacto (formato `"N%"`, sin decimales); cuando hay agentes corriendo o esperando se añade una segunda línea (ver "Agentes corriendo bajo el porcentaje"). El `TrayIcon` SHALL
conservarse en el estado de la app para poder actualizar el título después del
arranque sin recrear el icono ni perder su posición. El modo `off` MUST dejar el
ítem **solo con icono** (`set_title(None)`), que es el comportamiento por defecto.

#### Scenario: Etiqueta visible con datos
- **WHEN** el modo de la etiqueta es `session` y el snapshot indica 45 % de sesión
- **THEN** junto al icono del tray aparece el texto `45%`

#### Scenario: Agentes corriendo y esperando
- **WHEN** hay 3 agentes corriendo y 1 esperando
- **THEN** la segunda línea es `3 agentes · 1 esperando`

#### Scenario: Solo agentes esperando
- **WHEN** no hay agentes corriendo y hay 1 esperando
- **THEN** la segunda línea es `1 esperando`

#### Scenario: Un agente pasa a esperar
- **WHEN** el único agente corriendo pasa de `busy` a `waiting`
- **THEN** en el siguiente sondeo la segunda línea cambia de `1 agente` a `1 esperando`

#### Scenario: Modo solo icono por defecto
- **WHEN** el modo de la etiqueta es `off`
- **THEN** el ítem de la barra de menú muestra únicamente el icono, sin texto

#### Scenario: Se conserva la posición al actualizar
- **WHEN** el título cambia porque llega un snapshot nuevo
- **THEN** el mismo ítem del tray actualiza su texto en sitio, sin recrearse ni
  cambiar de posición

### Requirement: Contenido configurable de la etiqueta
La aplicación SHALL permitir configurar qué muestra la etiqueta entre los modos
`off`, `session` (porcentaje de la sesión de 5h), `week` (porcentaje de la semana)
y `max` (el mayor entre sesión y semana). El modo SHALL persistir en la tabla
`meta` bajo una clave dedicada y su valor por defecto MUST ser `off`. El sistema
SHALL exponer comandos Tauri para leer y escribir el modo
(`get_menubar_badge_mode` / `set_menubar_badge_mode`). Al escribirse un nuevo
modo, la etiqueta MUST re-aplicarse inmediatamente con el último snapshot conocido.

#### Scenario: Cambiar de modo actualiza la etiqueta al instante
- **WHEN** el usuario cambia el modo de `off` a `week` y la semana está al 56 %
- **THEN** el ítem de la barra de menú pasa a mostrar `56%` sin esperar al
  siguiente ciclo de datos

#### Scenario: Modo `max` toma el mayor porcentaje
- **WHEN** el modo es `max`, la sesión está al 20 % y la semana al 56 %
- **THEN** la etiqueta muestra `56%`

#### Scenario: Persistencia entre reinicios
- **WHEN** el usuario selecciona `session` y luego reinicia la app
- **THEN** al arrancar la etiqueta vuelve a mostrarse en modo `session`

### Requirement: Actualización por datos de límites
La etiqueta SHALL actualizarse a partir del mismo flujo de datos que alimenta el
popover: SHALL calcularse con el último snapshot al construir el tray (si existe)
y SHALL recalcularse cuando el backend emite `limits-updated`. La etiqueta MUST
NOT introducir un ciclo de polling propio adicional.

#### Scenario: Actualización por evento
- **WHEN** el backend emite `limits-updated` con un snapshot nuevo y el modo no es
  `off`
- **THEN** el texto de la etiqueta se recalcula y se actualiza con el nuevo
  porcentaje

#### Scenario: Valor inicial al arrancar
- **WHEN** la app arranca con un modo distinto de `off` y ya existe un snapshot
  reciente
- **THEN** la etiqueta muestra el porcentaje correspondiente desde el inicio

### Requirement: Estado sin datos disponibles
La etiqueta SHALL mostrar un marcador no numérico (`–`) en lugar de un porcentaje, siempre que el modo no sea `off`, en dos casos:
- los datos de límites **no** están disponibles (p.ej. token expirado o sin login);
- los datos están disponibles pero no existe ninguna ventana aplicable al modo, contando el respaldo semanal del modo `session`.

La etiqueta MUST NOT conservar el último valor como si fuera actual.

#### Scenario: Límites no disponibles
- **WHEN** el modo es `session` y el snapshot de límites no está disponible
- **THEN** la etiqueta muestra `–` en vez de un porcentaje

#### Scenario: Sin sesión ni semana
- **WHEN** el modo es `session` y el snapshot disponible no contiene ni sesión ni semana
- **THEN** la etiqueta muestra `–`

#### Scenario: No se muestran valores obsoletos
- **WHEN** los límites pasan de disponibles a no disponibles
- **THEN** la etiqueta reemplaza el porcentaje anterior por `–`

### Requirement: Orientación para priorizar el icono en macOS
La app SHALL ofrecer en el popover una ayuda breve que explique cómo reposicionar
el icono manualmente (⌘-arrastrar hacia la izquierda de la barra), dado que macOS
no permite a una app fijar el orden ni la prioridad de su ítem en la barra de
menú. Esta ayuda MUST NOT afirmar que la app puede forzar la visibilidad del ítem.

#### Scenario: Ayuda de reposicionamiento visible
- **WHEN** el usuario abre el popover y consulta las opciones de la etiqueta
- **THEN** se muestra una indicación de que puede arrastrar el icono con ⌘ para
  moverlo a una posición más visible

### Requirement: Respaldo semanal en modo sesión
Cuando el modo de la etiqueta es `session` y el snapshot de límites está disponible pero no contiene una ventana de sesión activa, la etiqueta SHALL mostrar el porcentaje de la semana precedido del prefijo `W ` (formato `"W N%"`, sin decimales) en lugar de `–`. El prefijo sirve para distinguirlo del porcentaje de sesión. Los modos `week` y `max` MUST conservar el formato `"N%"` sin prefijo.

#### Scenario: Sin sesión activa con semana disponible
- **WHEN** el modo es `session`, el snapshot está disponible, no hay sesión y la semana está al 56 %
- **THEN** la etiqueta muestra `W 56%`

#### Scenario: Vuelve la sesión
- **WHEN** el modo es `session` y llega un snapshot con sesión al 12 %
- **THEN** la etiqueta muestra `12%` sin prefijo

#### Scenario: Modo max sin sesión
- **WHEN** el modo es `max`, no hay sesión y la semana está al 56 %
- **THEN** la etiqueta muestra `56%` sin prefijo

### Requirement: Agentes corriendo bajo el porcentaje
Cuando el modo de la etiqueta no es `off` y hay al menos un agente de Claude Code corriendo (sesión con `status == "busy"` y proceso vivo) o esperando (`status == "waiting"` y proceso vivo), la etiqueta SHALL mostrar una **segunda línea** bajo el porcentaje. Los corriendo se muestran como `1 agente` o `N agentes`; los esperando se cuentan aparte y se añaden como ` · N esperando` solo cuando hay al menos uno. Si no hay corriendo pero sí esperando, la línea MUST ser solo `N esperando`. En macOS la etiqueta de dos líneas SHALL renderse con título atribuido (fuente de sistema pequeña, dígitos monoespaciados, color de etiqueta del sistema); al volver a una línea, la fuente MUST restablecerse. Sin agentes corriendo ni esperando la etiqueta MUST mostrar solo el porcentaje. El modo `off` MUST seguir siendo solo icono, sin segunda línea. En plataformas sin título multilínea se SHALL mostrar una sola línea (p. ej. `45% · 8` o `45% · 3 · 1 esperando`).

El conteo de agentes tiene su **propio sondeo local** cada 10 s sobre `~/.claude/sessions` (sin red ni SQLite) y recalcula la etiqueta solo cuando cambia el snapshot de agentes, incluido un cambio solo en los que esperan; no depende de `limits-updated`.

#### Scenario: Agentes corriendo
- **WHEN** el modo es `session`, la sesión está al 45 % y hay 8 agentes corriendo
- **THEN** la etiqueta muestra `45%` y debajo `8 agentes`

#### Scenario: Un solo agente
- **WHEN** hay exactamente un agente corriendo
- **THEN** la segunda línea es `1 agente`

#### Scenario: Ningún agente corriendo
- **WHEN** no hay agentes corriendo ni esperando
- **THEN** la etiqueta muestra solo el porcentaje, en una línea y con la fuente habitual

#### Scenario: Modo solo icono
- **WHEN** el modo es `off` y hay agentes corriendo
- **THEN** el ítem muestra únicamente el icono
