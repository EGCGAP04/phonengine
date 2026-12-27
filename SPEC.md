# PhonEngine — Especificación Técnica

## Objetivo
Motor determinista de evolución fonológica y reconstrucción comparativa escrito en Rust.
Modela cómo una protolengua (ej. latín clásico o protoindoeuropeo) evoluciona paso a paso
mediante leyes fonéticas ordenadas hacia uno o más dialectos hijos.

## Principios de diseño
1. **No operar sobre texto plano (`String`/`char`)**: Toda palabra se representa como
   `Vec<Segment>`, separando identidad fonológica intrínseca y prosodia.
2. **Reglas $N \to M$ basadas en rasgos y literales**: El motor soporta borrado ($1 \to 0$),
   epéntesis ($0 \to 1$), diptongación ($1 \to 2$), alargamiento compensatorio ($2 \to 1$)
   y metátesis ($2 \to 2$) desde el Hito 1.
3. **Trazabilidad sin ruido**: Toda derivación devuelve un `DerivationTrace` inmutable con
   la forma inicial, los pasos donde `word_after != word_before` (los emparejamientos vacuos
   no se registran) y la forma final.
4. **Determinismo total**: Prohibido iterar sobre estructuras no ordenadas (`HashMap`, `HashSet`)
   en el núcleo o en serialización. Usar `BTreeMap`, `BTreeSet` o `Vec`.
5. **Núcleo `std`-only**: `phonology`, `engine`, `dsl` y `comparative` usan exclusivamente la
   librería estándar de Rust. Crates externos solo en `cli` (Hito 4).
6. **Convención Unicode**: Toda entrada debe estar en UTF-8 NFC. En el Hito 1 los segmentos se
   ingresan separados por espacios (`v i t a m`, con prefijo `ˈ`/`ˌ` opcional para el acento:
   `v ˈi t a m`); en el Hito 2 el tokenizador *maximal munch*
   (`tokenize_word`) consume palabras sin espacios usando los símbolos del inventario ordenados por
   longitud descendente en bytes y soporta marcas IPA de acento `ˈ` (U+02C8) y `ˌ` (U+02CC).

## Modelo fonológico (`src/phonology/`)
- **Enums de rasgos (`Copy`, `Eq`, `Ord`)**:
  - `Manner`: `Stop`, `Fricative`, `Affricate`, `Nasal`, `Lateral`, `Rhotic`, `Approximant`, `Vowel`.
  - `Place`: `Bilabial`, `Labiodental`, `Dental`, `Alveolar`, `Postalveolar`, `Palatal`, `Velar`,
    `Uvular`, `Pharyngeal`, `Glottal`.
  - `Height`: `High`, `MidHigh`, `MidLow`, `Low`.
  - `Backness`: `Front`, `Central`, `Back`.
  - `Stress`: `Unstressed`, `Primary`, `Secondary`.
- **`FeatureBundle` (`Copy`, `Eq`, `Ord`)**:
  Combina `manner`, `place: Option<Place>`, `height: Option<Height>`, `backness: Option<Backness>`
  y booleanos `voiced`, `aspirated`, `palatalized`, `labialized`, `rounded`, `syllabic`, `long`.
- **Separación prosódica en `Segment`**:
  ```rust
  pub struct Segment {
      pub symbol: String,
      pub bundle: FeatureBundle,
      pub stress: Stress,
  }
  ```
  El acento (`Stress`) queda fuera de `FeatureBundle` para evitar explosión combinatoria en `Inventory`.
- **Coherencia de `Segment` con el inventario**: los campos de `Segment` son públicos.
  `Inventory::segment`, `Word::from_spaced` y `tokenize_word` construyen segmentos coherentes
  (`symbol` ↔ `bundle`); quien construya un `Segment` a mano es responsable de esa coherencia, porque
  `Pattern::Literal` y `NaturalClass` comparan `symbol` mientras que `FeaturePattern` compara `bundle`.
- **Formato espaciado y compacto con acento (`Word::to_spaced` / `Display`, `Word::to_compact` y `Word::from_spaced`)**:
  - `to_spaced` (y `Display`) escribe cada segmento como su símbolo, precedido de `ˈ` si tiene
    `Stress::Primary` o de `ˌ` si tiene `Stress::Secondary`, separados por espacios (`t e kʰ ˈeː s`).
  - `to_compact` escribe cada segmento concatenado sin espacios, precediendo cada segmento acentuado
    con `Stress::ipa_marker()` (`ˈ` o `ˌ`), p. ej. `tekʰˈeːs`. Cuando el acento recae solo en
    segmentos silábicos (`bundle.syllabic == true`), ninguna marca está registrada como símbolo en el
    inventario y el inventario no tiene ambigüedad *maximal munch*, es reversible con
    `tokenize_word`: `tokenize_word(&word.to_compact(), inventory) == Ok(word)`.
  - `from_spaced` acepta ese prefijo: si un token no es un símbolo registrado, empieza con una marca de
    acento que no está registrada como símbolo y el resto sí es un símbolo registrado, el segmento
    recibe el acento de la marca. En cualquier otro caso devuelve `InventoryError::UnknownSymbol` con el
    token completo.
  - Si ninguna marca está registrada como símbolo, el formato espaciado es reversible:
    `Word::from_spaced(&word.to_spaced(), inventory) == Ok(word)`.
- **Patrones y mutaciones explícitos**:
  - `FieldMatch<T>`: `Any`, `Is(T)`, `IsNone` (usado en `FeaturePattern` para consultar campos `Option<T>`).
  - `FieldUpdate<T>`: `Keep`, `Set(T)`, `Clear` (usado en `FeatureMutation` para actualizar campos `Option<T>`).
  - `FeaturePattern::matches(&self, bundle: &FeatureBundle) -> bool`.
  - `FeatureMutation::apply(&self, bundle: &FeatureBundle) -> FeatureBundle`.
- **Prosodia en patrones y mutaciones (Hito 5)**:
  - `FeatureBundle`, `FeaturePattern` y `FeatureMutation` permanecen estrictamente intrínsecos y `Copy`; el acento y las variables de asimilación operan al nivel de `Segment` y de regla.
  - `StressMatch` (`Copy`, `Eq`, `Ord`, `Default`): `Any` (por defecto), `Stressed` (`Primary | Secondary`), `Is(Stress)` (`Unstressed`, `Primary`, `Secondary`); expone `StressMatch::matches(&self, stress: Stress) -> bool`.
  - `StressUpdate` (`Copy`, `Eq`, `Ord`, `Default`): `Keep` (por defecto), `Set(Stress)`; expone `StressUpdate::apply(&self, stress: Stress) -> Stress`.
  - `LiteralStress` (`Clone`, `Eq`, `Default`): `Inherit` (herencia posicional de `v0.1.0`), `Set(Stress)` (asignación explícita) y `Var(String)` (copia el acento desde una variable ligada de dominio `Stress`).
- **Variables de rasgos y asimilación ($\alpha$, Hito 5)**:
  - `FeatureDomain` (`Copy`, `Eq`, `Ord`): `Manner`, `Place`, `Height`, `Backness`, `Bool`, `Stress`.
  - `FeatureField` (`Copy`, `Eq`, `Ord`): `Manner`, `Place`, `Height`, `Backness`, `Voiced`, `Aspirated`, `Palatalized`, `Labialized`, `Rounded`, `Syllabic`, `Long`, `Stress` (con métodos `domain(&self) -> FeatureDomain` e `is_bool(&self) -> bool`).
  - `VarPolarity` (`Copy`, `Eq`, `Ord`): `Same` (`α`) y `Opposite` (`-α`, solo válido para campos de dominio `Bool`).
  - `FeatureVar` (`Clone`, `Eq`, `Ord`): `{ pub field: FeatureField, pub name: String, pub polarity: VarPolarity }`.
  - `FeatureVarValue` (`Copy`, `Eq`, `Ord`): `Manner(Manner)`, `Place(Place)`, `Height(Height)`, `Backness(Backness)`, `Bool(bool)`, `Stress(Stress)`. Las dimensiones opcionales (`Place`, `Height`, `Backness`) solo ligan valores presentes (`Some(v)`): un segmento con `None` en ese campo no satisface una restricción de variable sobre ese campo.
  - `VarBindings`: mapa determinista (`BTreeMap<String, FeatureVarValue>`) que almacena los valores ligados durante el emparejamiento de una regla.
- **`Inventory` biyectivo**:
  Mantiene mapeo bidireccional determinista (`BTreeMap<String, FeatureBundle>` y
  `BTreeMap<FeatureBundle, String>`). `Inventory::insert()` valida unicidad en ambas direcciones
  y devuelve `Result<(), InventoryError>`. Toda mutación por rasgos se resuelve mediante
  `Inventory::resolve(&bundle)`; si el resultado no existe en el inventario, devuelve
  `Err(EngineError::UnmappedFeatureBundle { rule_id, bundle })`.
- **Estructura silábica (`src/phonology/syllable.rs`, Hito 8)**:
  - Las sílabas **se calculan bajo demanda y no se almacenan en `Word`**: `Word` sigue siendo
    `Vec<Segment>`, preservando `Eq`/`Ord` (claves de `BTreeMap`/`BTreeSet` en `reconstruct.rs`),
    el viaje redondo `tokenize_word` ↔ `to_compact` y la coherencia tras cada reescritura.
  - **Escala de sonoridad determinista** (`sonority_rank(bundle: &FeatureBundle) -> u8`):
    `Stop` = `1`, `Affricate` = `2`, `Fricative` = `3`, `Nasal` = `4`, `Lateral` = `5`,
    `Rhotic` = `5`, `Approximant` = `6`, `Vowel` = `7`.
  - **Tipos públicos**:
    - `SyllableWeight` (`Copy`, `Eq`, `Ord`): `Light`, `Heavy`.
    - `SyllableMatch` (`Copy`, `Eq`, `Ord`, `Default`): `{ pub open: Option<bool>, pub weight: Option<SyllableWeight> }` con constructores `new()`, `with_open(bool)`, `with_weight(SyllableWeight)`, `is_any(&self) -> bool` y `matches(&self, syllable: Option<&Syllable>) -> bool` (si `!is_any()` y `syllable` es `None`, devuelve `false`).
    - `OnsetSlot` (`Clone`, `Eq`, `Ord`): `Literal(String)`, `Features(FeaturePattern)` o `Class(BTreeSet<String>)`, con `matches(&self, segment: &Segment) -> bool`.
    - `SyllableConfig` (`Clone`, `Eq`, `Default`): `{ pub allowed_onsets: Option<Vec<Vec<OnsetSlot>>>, pub coda_is_heavy: bool }` (`Default`: `allowed_onsets: None`, `coda_is_heavy: true`).
    - `Syllable` (`Clone`, `Eq`): `{ pub onset: Range<usize>, pub nucleus: usize, pub coda: Range<usize>, pub weight: SyllableWeight }` con `span() -> Range<usize>`, `is_open() -> bool` (`coda.is_empty()`), `is_closed() -> bool`, `is_heavy() -> bool` y `is_light() -> bool`.
    - `WordSyllables` (`Clone`, `Eq`): resultado de `syllabify(word: &Word, config: &SyllableConfig) -> WordSyllables`; expone `syllables() -> &[Syllable]`, `len()`, `is_empty()`, `syllable_of(index: usize) -> Option<&Syllable>`, `is_boundary(gap_index: usize) -> bool`, `boundaries() -> &[bool]` (longitud `word.len() + 1`), y formateadores de diagnóstico `to_compact(&Word) -> String` y `to_spaced(&Word) -> String` que insertan `.` entre sílabas.
  - **Algoritmo determinista de silabificación (*Maximal Onset*)**:
    1. **Núcleos**: todo segmento con `bundle.syllabic == true` (vocales y consonantes silábicas) constituye un núcleo silábico independiente; dos segmentos silábicos adyacentes forman hiato con frontera `.` entre sí. Si la palabra no tiene ningún segmento silábico (`""`, `p t`), `syllabify` devuelve `WordSyllables` vacío (`syllables.is_empty()`, ninguna frontera `.`).
    2. **Bordes de palabra**: todas las consonantes anteriores al primer núcleo se adjuntan al ataque de la primera sílaba (`0..first_nucleus`, p. ej. `skˈo.lam`), y todas las consonantes posteriores al último núcleo se adjuntan a la coda de la última sílaba (`last_nucleus + 1..word.len()`). Así, toda palabra con al menos un núcleo queda particionada sin huecos ni solapamientos.
    3. **Grupos consonánticos intervocálicos** ($c_1 \dots c_k$ entre núcleo $i$ y núcleo $i+1$): se elige el sufijo más largo $c_j \dots c_k$ ($1 \le k - j + 1$) aceptado como ataque legal por `config`; el prefijo restante $c_1 \dots c_{j-1}$ pasa a la coda de la sílaba $i$.
       - Si `config.allowed_onsets` es `Some(templates)`: un sufijo es legal si coincide posición a posición con alguna plantilla de `templates` (si ninguno coincide, el ataque de la sílaba $i+1$ queda vacío y todas las consonantes pasan a la coda de la sílaba $i$).
       - Si `config.allowed_onsets` es `None` (política por defecto): es legal cualquier ataque de 1 segmento no silábico, o un ataque de 2 segmentos `(c1, c2)` donde `c1` es `Manner::Stop` o `Manner::Fricative` oral no sibilante (`Place::Bilabial | Labiodental | Dental | Velar | Uvular`) y `c2` es líquida (`Manner::Lateral | Rhotic`).
       - **Consonantes geminadas**: una consonante única con `+long` (p. ej. `tː`) intervocálica se adjunta íntegramente al ataque de la sílaba siguiente (`sa.gi.tːam`, dejando la sílaba anterior abierta y liviana). Cuando importe el cierre o peso heterosilábico de una geminada (p. ej. ley de la penúltima en `sagittam` → `sa.git.tam`), debe escribirse como dos segmentos consecutivos (`t t`).
    4. **Peso silábico**: una sílaba es `SyllableWeight::Heavy` si su núcleo tiene `bundle.long == true` o si `config.coda_is_heavy && !coda.is_empty()`; en caso contrario es `SyllableWeight::Light`.
    5. **Fronteras silábicas (`.`)**: para una palabra con $m \ge 1$ sílabas $[a_0, b_0), \dots, [a_{m-1}, b_{m-1})$, las posiciones de brecha con `is_boundary(idx) == true` son exactamente $\{0, b_0, b_1, \dots, b_{m-1}\}$ (incluyendo ambos bordes de palabra `0` y `word.len()`). Para $m = 0$, ningún índice es frontera silábica.

## Semántica del motor de reglas (`src/engine/`)
- **Estructura de `Rule`**:
  - `id: String` y `name: String`
  - `target: Vec<Pattern>` donde `Pattern` soporta literal por símbolo, `FeaturePattern`, clase natural o `Constrained(ConstrainedPattern)` (`ConstrainedPattern { pub base: PatternBase, pub stress: StressMatch, pub syllable: SyllableMatch, pub vars: Vec<FeatureVar> }`, con `PatternBase`: `Literal(String)`, `Features(FeaturePattern)`, `Class(NaturalClass)`). Las restricciones silábicas (`SyllableMatch`) consultan apertura y peso de la sílaba a la que pertenece el segmento evaluado; si la palabra no tiene sílabas (o el patrón se evalúa fuera de una palabra con `Pattern::matches`), cualquier restricción silábica no trivial (`!syllable.is_any()`) devuelve `false`. Las variables $\alpha$ operan únicamente sobre `FeatureField` (rasgos intrínsecos y `Stress`), no sobre apertura o peso silábico.
  - `replacement: Vec<ReplacementItem>` (`Literal(String)`, `LiteralWithStress { symbol: String, stress: LiteralStress }`, o `Mutate { source_index: usize, mutation: SegmentMutation }` donde `SegmentMutation { pub features: FeatureMutation, pub stress: StressUpdate, pub vars: Vec<FeatureVar> }` e implementa `From<FeatureMutation>`).
  - `environments: Vec<Environment>` donde `Environment { pub left: Vec<ContextElement>, pub right: Vec<ContextElement> }` (`vec![]` = regla incondicional; 1 o más entornos = disyunción evaluada de izquierda a derecha, ganando el primer entorno que coincida). `Rule::new(...)` construye una regla de entorno único `(left_context, right_context)` (o incondicional si ambos lados son vacíos), y `Rule::with_environments(...)` acepta múltiples ramas.
  - `mode: ApplicationMode` (`Simultaneous`, `LeftToRight`, `RightToLeft`)
- **Acento en el reemplazo** (sea `matched` el tramo de $N$ segmentos que coincidió con `target`):
  - `Mutate { source_index: k, mutation }` aplica `mutation.stress` (o la variable de dominio `Stress` indicada en `mutation.vars`) sobre `matched[k].stress` (`StressUpdate::Keep` conserva el acento de origen; `Set(s)` lo reemplaza).
  - `LiteralWithStress { symbol, stress }` con `LiteralStress::Set(s)` o `LiteralStress::Var(name)` emite ese acento explícitamente (sin heredar).
  - `Literal(symbol)` y `LiteralWithStress { symbol, stress: LiteralStress::Inherit }` en la posición `i` del reemplazo heredan el acento de `matched[i]` si `i < N`, ningún `Mutate` del mismo reemplazo tiene `source_index == i` y ningún otro ítem del mismo reemplazo asigna el acento explícitamente mediante `LiteralStress::Set(Primary | Secondary)` o `LiteralStress::Var(_)` (ese segmento o reemplazo ya gestiona el acento por otra vía). En cualquier otro caso, incluida la epéntesis ($N = 0$), emiten `Stress::Unstressed`.
  - Ejemplos: `o > u` sobre `pˈo` da `pˈu`; `ɛ[+stressed] > j e[+stressed]` sobre `pˈɛ` da `pjˈe`; `r t > t r` mantiene el acento por posición, mientras que `r t > $2 $1` lo mueve con cada segmento; `e > i e` acentúa `i` (posición 0), mientras que `e > i $1` acentúa solo `e`.
- **`ContextElement`**:
  - `WordBoundary` (`#`)
  - `SyllableBoundary` (`.`, Hito 8): aserción de ancho cero que coincide en cualquier brecha `idx` donde `syllables.is_boundary(idx)` es `true` (incluyendo los bordes de palabra `0` y `word.len()` siempre que la palabra tenga al menos una sílaba, de modo que `_ .` expresa «al final de su sílaba / en sílaba abierta»). A diferencia de `#`, puede aparecer en cualquier posición y múltiples veces en un mismo contexto (p. ej. `_ C* . C* V C* . C* V C* #`). Se evalúa deterministamente dentro del autómata DP (tanto en el camino rápido `Vec<bool>` como con variables $\alpha$) y actúa como anclaje válido para inserciones ($0 \to M$).
  - `Segment(Pattern)`
  - `Optional(Pattern)` (`(<patrón>)`, Hito 5): elemento opcional (0 o 1 segmento). Se evalúa deterministamente dentro del autómata DP junto con `ZeroOrMore`. Al poder consumir 0 segmentos, `Optional` tampoco ancla inserciones ni cuenta como posición de ligadura garantizada para variables $\alpha$.
  - `ZeroOrMore(Pattern)`: clausura de Kleene no local (`Patrón*`, p. ej. ley de Grassmann o armonía vocálica). En `matches_left_context` y `matches_right_context` se evalúa de forma determinista mediante alcanzabilidad DP / autómata finito sobre índices: cuando no hay variables $\alpha$ pendientes de ligar usa `Vec<bool>` en tiempo $O(|palabra| \cdot |contexto|)$ (sin recursión ni *backtracking* exponencial ante secuencias como `V* V*`), manteniendo compatibilidad exacta con `WordBoundary` (`#`), `SyllableBoundary` (`.`), `Segment(Pattern)` y `Optional(Pattern)`; cuando intervienen variables $\alpha$, el número de variables por regla queda acotado por `MAX_RULE_VARIABLES` y el presupuesto acumulado de estados DP por evaluación de entornos por `MAX_CONTEXT_STATES`.
- **Validaciones obligatorias de regla (`RuleError`)**:
  - Rechazar un `id` vacío o formado solo por espacios con `RuleError::EmptyId`.
  - Rechazar inserciones sin anclaje con `RuleError::UnconstrainedInsertion`: cuando `target.is_empty()`, `environments` debe ser no vacío y **cada** rama debe contener al menos un `WordBoundary`, `SyllableBoundary` o `Segment(Pattern)`. Un contexto formado solo por elementos `ZeroOrMore` y/u `Optional` coincide en cualquier brecha, así que no restringe la inserción.
  - Rechazar `Mutate { source_index, .. }` fuera de rango (`source_index >= target.len()`) con `RuleError::InvalidSourceIndex`.
  - Rechazar un `WordBoundary` fuera del borde exterior de cada rama del contexto con `RuleError::MisplacedWordBoundary { rule_id }`: en `left` solo puede ser el primer elemento y en `right` solo el último (como máximo uno por lado en cada rama). En otra posición nunca podría coincidir.
  - Validar variables $\alpha$ y restricciones en patrones/mutaciones (Hito 5, ampliado en Hito 7):
    - `InvalidVariableName { rule_id, var }`: nombre de variable vacío o formado solo por espacios.
    - `InvalidVariablePolarity { rule_id, var, field }`: `VarPolarity::Opposite` (`-α`) sobre un campo cuyo dominio no es `Bool`.
    - `IncompatibleVariableDomain { rule_id, var, first, second }`: una misma variable usada en dos dominios distintos dentro de la misma regla (campos booleanos distintos sí pueden compartir una variable de dominio `Bool`, p. ej. `[+stop, αvoiced] > [αaspirated]`).
    - `ConflictingFeatureConstraint { rule_id, field }`: un mismo campo restringido o mutado más de una vez en el mismo patrón o mutación (incluyendo concreto + variable, dos variables sobre el mismo campo, o `stress` concreto + variable de `stress`).
    - `UnboundVariable { rule_id, var }`: variable referenciada en `replacement` que no aparece en ninguna posición de ligadura garantizada (`target` o `ContextElement::Segment` en **todas** las ramas de `environments`; las apariciones dentro de `ZeroOrMore` u `Optional` no garantizan ligadura).
    - `TooManyVariables { rule_id, count, max }` (Hito 7): una regla no puede declarar más de `MAX_RULE_VARIABLES` (`4`, constante pública exportada desde `engine` y `lib.rs`) nombres distintos de variable $\alpha$. Junto con el presupuesto acumulado en tiempo de ejecución `MAX_CONTEXT_STATES` (`4_096`, constante pública exportada desde `engine` y `lib.rs`) por evaluación de entornos, garantiza consumo acotado de CPU y memoria incluso ante archivos DSL no confiables con variables de dominios multivaluados (p. ej. `Place`, de 10 valores) dentro de contextos `Optional` o `ZeroOrMore`.
- **Modos de ejecución (`ApplicationMode`)**:
  - **`Simultaneous`**: evalúa todas las coincidencias no solapadas de izquierda a derecha sobre un *snapshot* inmutable de la palabra antes de construir la salida (evita cascadas y bucles infinitos).
  - **`LeftToRight`**: pasada única de izquierda a derecha con mutación progresiva sobre la palabra `current` (permite *feeding* y *bleeding* deterministas con terminación garantizada en $O(|palabra|)$):
    - Para $N = target.len() \ge 1$: mantiene cursor `pos = 0` mientras `pos + N <= current.len()`. Evalúa target y contextos sobre `current`; si coincide, reemplaza `current[pos..pos + N]` por los $M$ segmentos producidos y avanza `pos += M` (no vuelve a inspeccionar lo recién emitido; `current.len() - pos` decrece estrictamente en $N$). Si no coincide, `pos += 1`.
    - Para epéntesis ($N = 0$): recorre las brechas `0..=current.len()` de izquierda a derecha; si inserta $M$ segmentos en `pos`, avanza saltando lo insertado y el siguiente segmento original (o termina si estaba al final `#`).
  - **`RightToLeft`**: espejo exacto de `LeftToRight` con pasada única de derecha a izquierda:
    - Para $N = target.len() \ge 1$: mantiene límite derecho exclusivo `end = current.len()` mientras `end >= N`, evalúa `current[end - N..end]` sobre `current`; si coincide, reemplaza ese tramo por los $M$ segmentos producidos y actualiza `end -= N` (lo recién emitido queda a la derecha y es visible en el `right` de posiciones anteriores). Si no coincide, `end -= 1`.
    - Para epéntesis ($N = 0$): recorre `pos` desde `current.len()` hasta `0`; cada inserción de $M$ segmentos en `pos` queda visible en el `right` de las posiciones anteriores.
  - **Re-silabificación dinámica y configuración silábica (Hito 8)**:
    - `apply_rule` y `derive` conservan su firma y utilizan `SyllableConfig::default()`.
    - `apply_rule_with_syllables(word, rule, inventory, syllable_config)` y `derive_with_syllables(initial, rules, inventory, syllable_config)` aplican una configuración silábica explícita.
    - `Rule::uses_syllables(&self) -> bool` detecta si la regla contiene algún `ContextElement::SyllableBoundary` o algún `ConstrainedPattern` con `!syllable.is_any()`. Si devuelve `false`, el aplicador omite por completo `syllabify` (costo cero para reglas no silábicas). Si devuelve `true`, calcula `syllabify` una vez sobre el *snapshot* en `Simultaneous`, y lo recalcula tras cada mutación de `current` en `LeftToRight` y `RightToLeft`.
    - La asignación y el desplazamiento de acento prosódico (como la ley de la penúltima del latín clásico) se expresan mediante reglas `Rule` estándar combinando `.`, `SyllableMatch` (`+heavy`/`-heavy`) y mutaciones `[+stressed]`/`[-stressed]`, sin introducir un tipo de regla separado.
- **Errores del motor (`EngineError`)**:
  - Variantes:
    - `UnmappedFeatureBundle { rule_id: String, bundle: FeatureBundle }`: una mutación produjo un bundle ausente del inventario.
    - `UnknownSymbol { rule_id: String, symbol: String }`: un `ReplacementItem::Literal` o `LiteralWithStress` no está registrado en el inventario.
    - `UnknownStage(String)`: consulta sobre una etapa inexistente en un `DialectTree`.
    - `StageNotDescendant { from_stage: String, target_stage: String }` (Hito 7): una etapa objetivo solicitada en `DialectTree::derive_stages` existe en el árbol pero no pertenece al subárbol enraizado en `from_stage`.
    - `ContextStateLimitExceeded { rule_id: String, limit: usize }` (Hito 7): la evaluación DP de ligaduras de entornos con variables $\alpha$ superó el presupuesto acumulado de `MAX_CONTEXT_STATES` (`4_096`) estados al evaluar `rule_id`.
    - `InvalidRule(RuleError)`: defensiva, si se violan invariantes de `Rule` durante la evaluación (p. ej. una variable sin ligar al evaluar un reemplazo).
    - `StageFailed { stage_id: String, source: Box<EngineError> }`: `derive_stage`, `derive_tree`, `derive_from_stage` y `derive_stages` envuelven así cualquier error producido al evaluar las reglas de una etapa.
  - Todo error de aplicación identifica la regla (`rule_id`) y, dentro de un árbol, la etapa. `Error::source()` de `StageFailed` devuelve el error envuelto, y `Display` encadena el contexto (`stage "attic": rule "a_raising": ...`).
- **Variables de asimilación y disimilación (notación $\alpha$, Hito 5)**:
  - Orden determinista de ligadura por candidato de `target`: primero se evalúa `target` de izquierda a derecha (posiciones fijas, ligadura única en `VarBindings`). Si `environments` está vacío, la coincidencia es válida con esas ligaduras; de lo contrario se evalúan las ramas en el orden declarado hasta encontrar la primera que coincida.
  - Dentro de cada rama se propaga `VarBindings` primero por `left` (desde el foco `_` hacia la izquierda) y luego por `right` (desde el foco `_` hacia la derecha). Si múltiples caminos a través de `ZeroOrMore` / `Optional` satisfacen la misma rama con distintas asignaciones, gana deterministamente la asignación ligada más cercana al foco (`_`, menor distancia al foco). Para reglas sin variables (o cuando no quedan variables sin ligar al entrar en un contexto), el emparejador usa el camino rápido `Vec<bool>` en $O(|palabra| \cdot |contexto|)$; con variables pendientes de ligar, cada llamada de evaluación de entornos comparte un presupuesto acumulado de `MAX_CONTEXT_STATES` estados totales a lo largo de todas las capas y combinaciones de ligaduras izquierda/derecha —cobrando además `env.right.len()` estados por cada ligadura izquierda adicional evaluada sobre el contexto derecho, incluso cuando este usa el camino rápido— y devuelve `EngineError::ContextStateLimitExceeded` si se excede.

## Árbol de dialectos y etapas cronológicas (`src/engine/dialect.rs`)
- **Nodos y árbol (`DialectNode`, `DialectTree`)**:
  - `DialectNode`: `id: String`, `name: String`, `parent: Option<String>`, `rules: Vec<Rule>`.
  - `DialectTree`: almacena los nodos en `BTreeMap<String, DialectNode>` (determinismo estricto) y una `SyllableConfig` compartida por todas sus etapas (Hito 8; `DialectTree::new` usa `SyllableConfig::default()`, y `DialectTree::with_syllable_config(nodes, syllable_config)` permite fijarla explícitamente, consultable mediante `DialectTree::syllable_config(&self)`). Todas las etapas se evalúan contra un mismo `Inventory`, que se pasa en cada llamada a `derive_stage` / `derive_tree` / `derive_from_stage` / `derive_stages` (el árbol no lo almacena). Al llevar `syllable_config` en el árbol, `verify_proto`, `verify_proto_batch`, `reconstruct_guided` y `reconstruct_batch_guided` heredan automáticamente la configuración silábica sin cambiar sus firmas.
  - Los `id` de regla deben ser únicos **dentro de cada etapa** (desambiguados por `stage_id` en `StageTrace`); `DialectTree::new` lo valida.
- **Validaciones (`DialectError`, implementa `Display` y `std::error::Error`)**:
  - `EmptyTree`: árbol sin etapas.
  - `EmptyStageId`: etapa con `id` vacío o solo espacios.
  - `DuplicateStageId(String)`: dos etapas con el mismo `id`.
  - `UnknownParent { stage_id: String, parent_id: String }`: referencia a una etapa padre inexistente.
  - `MissingRoot` / `MultipleRoots(Vec<String>)`: el árbol debe tener exactamente una raíz (`parent: None`).
  - `CycleDetected(Vec<String>)`: ciclo en las referencias `parent`.
  - `DuplicateRuleId { stage_id: String, rule_id: String }`: dos reglas con el mismo `id` dentro de una etapa.
- **Evaluación y trazabilidad (`StageTrace`, `DialectTrace`, `TreeDerivation`)**:
  - `StageTrace { stage_id: String, stage_name: String, trace: DerivationTrace }`: envuelve la derivación de una etapa (omitiendo pasos vacuos en `trace`).
  - `DialectTree::derive_stage(&self, initial: &Word, target_stage: &str, inventory: &Inventory) -> Result<DialectTrace, EngineError>`: ejecuta las etapas en orden cronológico a lo largo del camino raíz → `target_stage`, devolviendo `DialectTrace { initial, target_stage, stages: Vec<StageTrace>, final_word }` (o `Err(EngineError::UnknownStage)` si `target_stage` no existe; los errores de una etapa llegan envueltos en `EngineError::StageFailed`).
  - `DialectTree::derive_tree(&self, initial: &Word, inventory: &Inventory) -> Result<TreeDerivation, EngineError>`: recorre todo el árbol en orden topológico/DFS determinista **reutilizando** el `final_word` de cada etapa padre al evaluar sus hijas (sin recalcular ancestros compartidos). Expone `root_id()`, `initial()`, `stages() -> &BTreeMap<String, StageTrace>`, `word_at(stage_id) -> Option<&Word>`, `path_to(stage_id) -> Option<Vec<&StageTrace>>` y `leaf_outcomes() -> BTreeMap<&str, &Word>` (base directa para comparación de dialectos).
  - `DialectTree::derive_from_stage(&self, word_at_stage: &Word, start_stage: &str, inventory: &Inventory) -> Result<TreeDerivation, EngineError>` (Hito 6): trata `word_at_stage` como la forma **ya producida al finalizar `start_stage`** (registra un `StageTrace` sin pasos para `start_stage` con `initial == final == word_at_stage`) y deriva deterministamente solo sus descendientes estrictos aplicando las reglas de cada etapa descendiente. En el `TreeDerivation` devuelto, `root_id()`, `initial()` y `path_to()` parten desde `start_stage` (no desde la raíz global del árbol). Devuelve `Err(EngineError::UnknownStage)` si `start_stage` no existe en el árbol. Permite verificar protoformas de subgrupos intermedios (p. ej. `proto_greek` o `western_romance`) sin volver a aplicar las reglas que condujeron hasta `start_stage`.
  - `DialectTree::derive_stages(&self, initial: &Word, from_stage: Option<&str>, target_stages: &[&str], inventory: &Inventory) -> Result<TreeDerivation, EngineError>` (Hito 7): derivación parcial determinista restringida exclusivamente a la unión de los caminos `resolved_from → target` para cada `target` en `target_stages` (reutilizando ancestros compartidos y compartiendo el mismo núcleo de recorrido topológico que `derive_tree` y `derive_from_stage`).
    - Resuelve `resolved_from = from_stage.unwrap_or_else(|| self.root_id())` y valida que exista (`EngineError::UnknownStage`).
    - Si `from_stage` es `None` o coincide con `self.root_id()`, aplica también las reglas de la raíz (coherente con `derive_tree`, `run` y `compare`). Si `from_stage` es `Some(s)` con `s != self.root_id()`, trata `initial` como forma ya producida al finalizar `s` sin re-aplicar sus reglas (coherente con `derive_from_stage`).
    - Valida cada etapa de `target_stages`: devuelve `EngineError::UnknownStage` si no existe en el árbol o `EngineError::StageNotDescendant { from_stage, target_stage }` si existe pero no pertenece al subárbol de `resolved_from`.
    - Las etapas ajenas a esos caminos no se evalúan, evitando que un fallo de inventario en una rama no consultada aborte `compare`, `verify` o `reconstruct`. Si `target_stages` está vacío, devuelve únicamente el `StageTrace` de `resolved_from`. En el `TreeDerivation` devuelto, `leaf_outcomes()` proyecta únicamente las hojas del árbol global presentes en el subconjunto derivado (si solo se solicitaron etapas intermedias, `leaf_outcomes()` queda vacío; consultá cada etapa con `word_at()`).

## Estructura de módulos
```text
src/
├── lib.rs           # API pública del crate (consumida por tests/ y main.rs)
├── main.rs          # Punto de entrada mínimo; declara `mod cli;` y despacha a `src/cli/`
├── phonology/       # Features, Pattern/Mutation, Segment, Inventory, Word, Syllable (Hito 8)
├── engine/          # Rule, Context (local, SyllableBoundary, Optional, ZeroOrMore), Applier (3 modos), DialectTree, DerivationTrace, Errors
├── dsl/             # Lexer, parser recursive descent (`Program`, incl. `stage` y `syllable`), diagnósticos y maximal munch
├── comparative/     # Distancia fonológica, alineamiento, correspondencias, verificación y reconstrucción automática de protoformas (Hitos 6–7)
└── cli/             # Comandos `run`, `trace`, `compare`, `align`, `correspondences`, `verify`, `reconstruct`, `CliError` y exportación a texto / Markdown / JSON
tests/
├── fixtures/        # Casos de prueba golden y tablas comparativas (TSV)
├── golden_mvp.rs    # Suite de integración contra fixtures
├── dsl_mvp.rs       # Suite de integración DSL + maximal munch
├── dialect_tree.rs  # Suite de integración de árboles de dialectos, bloques stage y modos direccionales
├── cli.rs           # Suite de integración end-to-end del binario CLI
├── examples.rs      # Suite de integración de gramáticas históricas reales (Hito 5)
├── comparative.rs   # Suite de integración de reconstrucción comparativa y automática (Hitos 6–7)
└── syllables.rs     # Suite de integración de estructura silábica, fronteras '.' y asignación de acento (Hito 8)
examples/            # Gramáticas históricas reales en DSL (Hito 5)
├── latin_to_romance.phon
└── pie_to_greek.phon
```

## Hoja de ruta
- **Hito 1 (Completado)**: `phonology/` + `engine/` + `tests/golden_mvp.rs` pasando.
- **Hito 2 (Completado)**: `dsl/` (parser *recursive descent* manual, declaraciones `segment`/`class`/`rule`, diagnósticos con `Span`, tokenizador *maximal munch* con marcas de acento `ˈ`/`ˌ`).
- **Hito 3 (Completado)**: Árbol de dialectos y etapas cronológicas (`DialectTree`, bloques `stage` en DSL), modos direccionales (`LeftToRight`, `RightToLeft`) y contextos no locales (`ZeroOrMore`). Incluye las correcciones de la revisión de los Hitos 0–3: herencia de acento en reemplazos literales, validación de `#` y de inserciones, errores con contexto de regla y etapa, acento en el formato espaciado y diagnósticos del DSL.
- **Hito 4 (Completado)**: CLI con `clap` (`run`, `trace`, `compare`), `Word::to_compact` y exportación determinista a texto plano, Markdown y JSON (serializado a mano, sin `serde`).
- **Hito 5 (Completado)**: Expresividad fonológica — restricciones y mutaciones de acento (`StressMatch`, `StressUpdate`, `LiteralStress`), variables de asimilación/disimilación $\alpha$, entornos múltiples (`|`) y elementos opcionales (`(X)`), más gramáticas históricas reales en `examples/` verificadas por integración.
- **Hito 6 (Completado)**: Reconstrucción comparativa — módulo `src/comparative/` (`std`-only, aritmética entera exacta) con distancia fonológica sobre `FeatureBundle`, alineamiento determinista por pares y múltiple, extracción de tablas de correspondencias sonoras regulares y verificación de protoformas contra un `DialectTree`, más los subcomandos CLI `align`, `correspondences` y `verify`.
- **Hito 7 (Completado)**: Reconstrucción automática de protoformas — derivación parcial por ancestros (`DialectTree::derive_stages`), topes `MAX_RULE_VARIABLES` y `MAX_CONTEXT_STATES` en reglas con variables $\alpha$, inferencia determinista de proto-segmentos por columna (centroide plano o parsimonia exacta de Sankoff sobre `DialectTree`), generación *beam* determinista, evaluación y refinamiento local guiado tolerante a `EngineError` por candidato (`src/comparative/reconstruct.rs`), subcomando CLI `reconstruct` (tabla TSV y formas posicionales) y mejoras de calidad CLI (#7–#12).
- **Hito 8 (Completado)**: Estructura silábica y fonología prosódica — silabificación determinista bajo demanda por *Maximal Onset* (plantillas configurables o política por defecto obstruyente + líquida, más la escala auxiliar `sonority_rank` en `src/phonology/syllable.rs`), fronteras silábicas `.` (`ContextElement::SyllableBoundary`) en contextos, predicados de apertura y peso silábico (`SyllableMatch`: `+open`/`-open`, `+closed`/`-closed`, `+heavy`/`-heavy`, `+light`/`-light`, `syllable=open|closed|heavy|light`), bloque opcional `syllable { ... }` en DSL, reescritura con `.` de las reglas de sílaba abierta en `examples/latin_to_romance.phon` y asignación/desplazamiento de acento (ley de la penúltima del latín clásico) con reglas estándar.
- **Hito 9 (Planificado)**: Análisis fonológico y ergonomía de CLI — subcomando `syllabify`, análisis de interacciones entre reglas (*feeding*/*bleeding* y cronología relativa), diagnósticos DSL mejorados y gramáticas de ejemplo con acento/sílabas.
- **Hito 10 (Planificado)**: Fronteras morfológicas, estratos léxicos y préstamos — fronteras de morfema (`+`), excepciones léxicas controladas e ingreso de préstamos en etapas intermedias del `DialectTree`.
- **Hito 11 (Planificado)**: Inferencia filogenética y descubrimiento de leyes fonéticas — inferencia de árboles dialectales desde conjuntos de cognados, inducción de leyes sonoras desde tablas de correspondencias y mejoras de reconstrucción.
- **Hito 12 (Planificado)**: Interfaz visual interactiva — frontend/crate separado (manteniendo el núcleo `std`-only) para explorar `DialectTree`, trazas paso a paso con sílabas, tablas comparativas y *playground* del DSL.

## Lenguaje DSL y tokenizador maximal munch (`src/dsl/`)

### Salida del parser (`Program`)
El parser *recursive descent* manual expone `parse_program(source: &str) -> Result<Program, DslError>` y devuelve:
- `inventory: Inventory`: construido a partir de las declaraciones `segment` (puede quedar vacío si el archivo solo declara clases y reglas/etapas).
- `classes: BTreeMap<String, NaturalClass>`: clases naturales declaradas, ordenadas de forma determinista.
- `syllable_config: SyllableConfig` (Hito 8): configuración silábica parseada del bloque opcional `syllable { ... }` (o `SyllableConfig::default()` si se omite; también se adjunta a `dialect_tree` si existen bloques `stage`).
- `rules: Vec<Rule>`: lista ordenada de reglas de nivel superior (vacía si el archivo define etapas `stage`).
- `dialect_tree: Option<DialectTree>`: `Some(tree)` si el archivo declara bloques `stage`, o `None` si usa reglas planas de nivel superior.

Adicionalmente, `Program::validate_against(&self, inventory: &Inventory) -> Result<(), DslError>` verifica que todos los símbolos literales usados en `class`, `syllable { onset: ... }`, `Pattern::Literal`, `PatternBase::Literal`, `ReplacementItem::Literal` y `ReplacementItem::LiteralWithStress` (tanto en reglas de nivel superior como dentro de etapas `stage`) existan en un `Inventory` dado.
- **Validación automática**: si el programa declara al menos un `segment`, `parse_program` ejecuta `validate_against(&inventory)` sobre ese inventario antes de devolverlo. Si no declara ninguno (inventario externo), quien llama debe ejecutar `validate_against` con el inventario que vaya a usar.
- **Clases usadas antes de declararse**: si un símbolo desconocido de un patrón (`target` o contexto) coincide con el nombre de una `class` declarada más adelante, el error es `DslErrorKind::ClassUsedBeforeDeclaration(String)` en lugar de `UnknownSymbol`.
- `validate_against` revisa los símbolos registrados durante el parseo: las reglas que se agreguen o modifiquen después en `Program` no se revalidan.

### Léxico y comentarios
- Entrada en UTF-8 NFC. Un BOM UTF-8 (U+FEFF) al inicio de la fuente se ignora: los offsets en bytes de `Span` siguen contando desde el inicio real del texto, y la columna del primer carácter es 1.
- Comentarios de línea con `//` hasta el final de la línea (no usar `#`, que representa `ContextElement::WordBoundary`).
- Palabras reservadas de inicio de declaración: `segment`, `class`, `rule`, `stage` (`from` es palabra clave contextual en la cabecera de `stage`, y `syllable` es palabra clave contextual en nivel superior cuando va seguida de `{`, sin reservarla como identificador general).
- Símbolos fonológicos e identificadores sin comillas: secuencias Unicode sin espacios que no contengan operadores ni delimitadores del DSL (`{ } [ ] ( ) , : = > / _ # * + - $ | " ;`). Se permiten `-`, `_` y `.` internos en identificadores/rasgos compuestos (`mid-high`, `mid-low`, `left-to-right`, `right-to-left`, `final_m_loss`, `r.1`, `proto.x`), mientras que un `-` inicial siempre se tokeniza como signo negativo y un `_` inicial o aislado siempre se tokeniza como marcador de foco del contexto (`_`). `.` no es un operador léxico global: se interpreta como frontera silábica (`ContextElement::SyllableBoundary`) únicamente cuando aparece aislado dentro de un contexto de regla (separado por espacios, igual que `_` y `#`). `|` se tokeniza como `TokenKind::Pipe` para separar entornos alternativos.
- Literales entre comillas dobles `"..."` para nombres legibles de reglas, con soporte de escapes `\"` y `\\`.

### Declaración de inventario (`segment`)
```text
segment <símbolo> = [ <lista_de_rasgos> ]
```
- Puede extenderse en múltiples líneas dentro de `[...]`.
- El rasgo `manner` es obligatorio (en forma corta `stop` / `+stop` / `vowel` / `+vowel` o explícita `manner=stop`).
- Valores por defecto coherentes con `FeatureBundle::vowel` y `FeatureBundle::consonant`:
  - Si `manner == Vowel`: `voiced = true`, `syllabic = true`, resto de booleanos `false`, y `place = None`, `height = None`, `backness = None`.
  - Si `manner != Vowel`: todos los booleanos en `false`, y `place = None`, `height = None`, `backness = None`.
  - Cualquier rasgo especificado en `[...]` sobrescribe el valor por defecto.
- Se registra mediante `Inventory::insert(...)`: colisiones de símbolo (`DuplicateSymbol`), de `FeatureBundle` (`DuplicateBundle`, violación de biyectividad) o símbolos inválidos devuelven `DslError` con el `Span` de la declaración. El identificador aislado `.` está reservado para fronteras silábicas en contextos y se rechaza como símbolo de `segment` con `DslErrorKind::UnexpectedToken`.

### Declaración de clases naturales (`class`)
```text
class <nombre> = { <símbolo>, <símbolo>, ... }
```
- Admite coma final opcional y saltos de línea dentro de `{...}`.
- Requiere al menos un miembro; rechaza nombres de clase duplicados, el nombre reservado `.` (`DslErrorKind::UnexpectedToken`) y miembros repetidos dentro de la misma declaración.

### Declaración opcional de estructura silábica (`syllable`, Hito 8)
```text
syllable {
  onset: <patrón_1> ... | <patrón_2> ...
  coda_weight: heavy | light
}
```
- Declaración opcional de nivel superior compartida por todas las reglas y etapas del programa (a lo sumo un bloque por archivo; repetirlo devuelve `DslErrorKind::DuplicateSyllableConfig`, y un bloque vacío devuelve `DslErrorKind::EmptySyllableConfig`).
- Directivas soportadas (en cualquier orden, a lo sumo una vez cada una, separadas por saltos de línea; repetir una directiva devuelve `DslErrorKind::DuplicateSyllableDirective` y una directiva desconocida devuelve `DslErrorKind::UnknownSyllableDirective`):
  - `onset: <rama_1> | <rama_2> | ...` (admite saltos de línea tras `|`): cada rama es una secuencia no vacía de uno o más elementos base (símbolo literal, `class` ya declarada o bloque de rasgos intrínsecos `[...]`; se rechazan acento, variables $\alpha$ y predicados silábicos dentro de `onset`). Los símbolos literales se registran para `Program::validate_against` (incluyendo `ClassUsedBeforeDeclaration`).
  - `coda_weight: heavy | light` (opcional; por defecto `heavy`, mapea a `SyllableConfig::coda_is_heavy`).

### Especificación de rasgos `[...]`
La misma sintaxis de lista de rasgos separada por comas se aplica en `segment`, `FeaturePattern` y `FeatureMutation`:
- **Booleanos**: `+voiced` / `-voiced`, `+aspirated` / `-aspirated`, `+palatalized` / `-palatalized`, `+labialized` / `-labialized`, `+rounded` / `-rounded`, `+syllabic` / `-syllabic`, `+long` / `-long`.
- **Enumerados** (los nombres de todas las variantes son disjuntos entre sí):
  - `Manner`: `stop`, `fricative`, `affricate`, `nasal`, `lateral`, `rhotic`, `approximant`, `vowel` (forma corta `stop` / `+stop` o `manner=stop`).
  - `Place`: `bilabial`, `labiodental`, `dental`, `alveolar`, `postalveolar`, `palatal`, `velar`, `uvular`, `pharyngeal`, `glottal` (forma corta `velar` / `+velar` o `place=velar`).
  - `Height`: `high`, `mid-high`, `mid-low`, `low` (forma corta `mid-high` / `+mid-high` o `height=mid-high`).
  - `Backness`: `front`, `central`, `back` (forma corta `front` / `+front` o `backness=front`).
- **Ausencia / limpieza de dimensiones opcionales**: `-place` / `place=none`, `-height` / `height=none`, `-backness` / `backness=none` (mapean a `FieldMatch::IsNone` en patrones, `FieldUpdate::Clear` en mutaciones, y `None` en `segment`).
- **Acento prosódico (Hito 5, solo en patrones, mutaciones y literales de regla)**:
  - En `segment`, cualquier especificación de acento se rechaza con `DslErrorKind::StressInSegmentDecl`.
  - En patrones (`target` y contextos): `+stressed` (`StressMatch::Stressed`), `-stressed` / `stress=unstressed` (`StressMatch::Is(Stress::Unstressed)`), `stress=primary` (`StressMatch::Is(Stress::Primary)`), `stress=secondary` (`StressMatch::Is(Stress::Secondary)`).
  - En mutaciones (`[...]` y `$k[...]`) y sufijos de literales de reemplazo (`e[...]`): `+stressed` / `stress=primary` (`StressUpdate::Set(Stress::Primary)`), `-stressed` / `stress=unstressed` (`StressUpdate::Set(Stress::Unstressed)`), `stress=secondary` (`StressUpdate::Set(Stress::Secondary)`).
- **Variables $\alpha$ de asimilación/disimilación (Hito 5, solo en reglas)**:
  - En `segment`, cualquier variable se rechaza con `DslErrorKind::VariableInSegmentDecl`.
  - **Notación griega prefija**: una letra griega minúscula (`α`..`ω`) inmediatamente pegada al nombre del campo (`αplace`, `αbackness`, `αvoiced`, `+αvoiced`, `-αvoiced`, `αstress`).
  - **Notación explícita `campo=var`**: acepta letras griegas minúsculas (`place=α`, `voiced=-α`) y nombres ASCII prefijados con `@` (`place=@p`, `voiced=-@v`, donde `@` va seguido de uno o más caracteres ASCII alfanuméricos o `_`).
  - La polaridad negativa (`-α...` / `=-α` / `=-@v`) es válida únicamente sobre campos booleanos (`voiced`, `aspirated`, `palatalized`, `labialized`, `rounded`, `syllabic`, `long`); en cualquier otro campo devuelve un diagnóstico `InvalidFeatureValue`.
- **Predicados silábicos (Hito 8, solo en patrones de `target` y contextos)**:
  - Abreviaturas con signo: `+open` / `-closed` (`open: Some(true)`), `-open` / `+closed` (`open: Some(false)`), `+heavy` / `-light` (`weight: Some(Heavy)`), `-heavy` / `+light` (`weight: Some(Light)`).
  - Forma explícita `syllable=<valor>`: `syllable=open`, `syllable=closed`, `syllable=heavy`, `syllable=light`.
  - Se pueden combinar ambas dimensiones en un mismo bloque (`[vowel, +open, +heavy]`), pero especificar la misma dimensión más de una vez (p. ej. `[+open, +closed]` o `[+heavy, syllable=light]`) devuelve `DslErrorKind::DuplicateFeature`.
  - Se admiten tanto en bloques `[...]` como en sufijos de literales o clases (`V[+stressed, +open]`, `ɛ[+stressed, +open]`).
  - Se rechazan en declaraciones `segment` (`DslErrorKind::SyllableInSegmentDecl`), en reemplazos (`DslErrorKind::SyllableInReplacement`, incluyendo `[...]`, `$k[...]` y literales `e[...]`) y en plantillas `onset:` de `syllable { ... }`.
- **Validaciones**: rechazar `-manner` / `manner=none`, la negación de variantes enumeradas (`-stop`, `-velar`, etc.) y campos repetidos dentro del mismo `[...]` (incluyendo concreto + variable, múltiples variables sobre el mismo campo, o predicados silábicos duplicados en la misma dimensión).

### Declaración de reglas (`rule`)
```text
rule <id> ["<nombre>"] [(simultaneous | left-to-right | right-to-left)]:
  <target> > <replacement> [/ <left_context> _ <right_context> [| <left_2> _ <right_2> ...]]
```
- Tras `:`, se permiten saltos de línea y comentarios opcionales; los entornos alternativos separados por `|` también admiten saltos de línea opcionales antes o después de `|` para alinear ramas largas, mientras que cada rama permanece en una única línea lógica.
- Si se omite `"<nombre>"`, `name` toma el valor de `id`. Si se omite el modo, se usa `ApplicationMode::Simultaneous`.
- **Vacío en `target` o `replacement`**: `∅` (U+2205) o alias ASCII `0` (epéntesis $0 \to M$ y borrado $N \to 0$).
- **Patrones en `target` y contextos**:
  - Un identificador que coincide con una `class` declarada previamente se resuelve como `Pattern::Class`; en caso contrario, como `Pattern::Literal`.
  - Un bloque `[...]` se resuelve como `Pattern::Features(FeaturePattern)` (o `Pattern::Constrained` si incluye acento, predicados silábicos o variables $\alpha$).
  - Sufijo `[...]` adyacente (sin espacio) tras un identificador literal o clase (`V[+stressed]`, `ɛ[+stressed, +open]`, `N[αplace]`): produce `Pattern::Constrained` manteniendo el literal o clase como `base` y aplicando únicamente restricciones de acento, predicados silábicos y/o variables $\alpha$. Incluir rasgos intrínsecos de `FeatureBundle` en este sufijo se rechaza con `DslErrorKind::FeaturesOnNonFeaturePattern`.
- **Reemplazos ($N \to M$)**:
  - Un símbolo literal produce `ReplacementItem::Literal` (usar el nombre de una `class` en `replacement` es error).
  - Un símbolo literal con sufijo `[...]` adyacente (sin espacio, p. ej. `e[+stressed]`, `j[-stressed]`, `e[stress=secondary]`, `e[αstress]`) produce `ReplacementItem::LiteralWithStress`. Solo admite acento o variable de dominio `Stress`; incluir rasgos intrínsecos de `FeatureBundle` se rechaza con `DslErrorKind::FeaturesOnLiteralReplacement`.
  - Mutación implícita `[...]`: permitida únicamente cuando `target.len() == 1` (`source_index: 0`); si `target.len() != 1`, produce error de ambigüedad. Admite rasgos, acento y variables $\alpha$ mediante `SegmentMutation`.
  - Referencia indexada 1-based `$1`, `$2`, ... (mapeada a `source_index = k - 1`):
    - `$k` sin corchetes equivale a `ReplacementItem::Mutate { source_index: k - 1, mutation: SegmentMutation::default() }` (copia el segmento preservando su `stress`).
    - `$k[...]` sin espacio entre `$k` y `[` aplica la `SegmentMutation` especificada al segmento `k - 1` (si hay espacio entre `$k` y `[`, se interpretan como dos ítems distintos).
    - `$0` o `$k > target.len()` producen error de diagnóstico.
- **Contexto (`/ <left_context> _ <right_context> [| ...]`)**:
  - Opcional; si aparece `/`, exige al menos una rama y exactamente un `_` en cada rama. Si una rama no tiene un `_` aislado pero algún identificador del contexto contiene `_` (p. ej. `V_V`, que se lexea como un solo identificador), el error es `DslErrorKind::FocusInsideIdentifier(String)` en lugar de `MissingContextFocus`, para sugerir separar el foco con espacios (`V _ V`).
  - Soporta `#` (`ContextElement::WordBoundary`), `.` aislado (`ContextElement::SyllableBoundary`, Hito 8; rechaza `.*` y `(.)`), `<patrón>` (`ContextElement::Segment`), `<patrón>*` (`ContextElement::ZeroOrMore`) y `(<patrón>)` (`ContextElement::Optional`, exactamente un patrón dentro de los paréntesis; rechaza `(#)`, `(.)` y `(<patrón>)*`). Un `#` fuera del borde exterior de cualquier rama se rechaza con `RuleError::MisplacedWordBoundary`.
- **Validaciones finales**: rechazar IDs de regla duplicados en el mismo ámbito (nivel superior o misma etapa `stage`); cada regla se construye mediante `Rule::with_environments` (propagando `RuleError` envuelto en `DslError` con el `Span` de la regla).

### Declaración de etapas y árbol de dialectos (`stage`)
```text
stage <id> ["<nombre>"] [from <padre_id>] {
  rule ...
}
```
- `segment` y `class` siguen siendo declaraciones de nivel superior compartidas por todas las etapas.
- Si se omite `"<nombre>"`, `name` toma el valor de `id`.
- Si se omite `from <padre_id>`, la etapa es raíz (`parent: None`).
- El cuerpo `{ ... }` admite cero o más declaraciones `rule` (los IDs de regla deben ser únicos dentro de cada etapa).
- No se pueden mezclar declaraciones `rule` sueltas de nivel superior y bloques `stage` en el mismo archivo (`DslErrorKind::MixedTopLevelRulesAndStages`).
- El árbol resultante se valida con `DialectTree::with_syllable_config` (heredando `syllable_config`), envolviendo cualquier `DialectError` en `DslErrorKind::InvalidDialectTree(DialectError)`. El `Span` apunta a la cabecera de la etapa involucrada; para `DuplicateStageId`, a la declaración repetida (no a la primera).

### Diagnósticos (`Span` y `DslError`)
- `Span { start: usize, end: usize, line: usize, column: usize }`: offsets en bytes `[start, end)` y posición inicial 1-based en escalares Unicode (`line`, `column`).
- `DslError { kind: DslErrorKind, span: Span }`: implementa `Display` (formato `<line>:<column>: <mensaje>`) y `std::error::Error`, cubriendo errores léxicos, sintácticos, semánticos (clases duplicadas/vacías, referencias `$k` inválidas, colisiones de `Inventory`, IDs de regla duplicados, símbolos desconocidos y clases usadas antes de declararse) y `RuleError`.

### Tokenizador *maximal munch* (`tokenize_word`)
- Firma pública: `tokenize_word(input: &str, inventory: &Inventory) -> Result<Word, TokenizeError>`.
- Orden determinista de candidatos del inventario: `(Reverse(symbol.len()), symbol)` (longitud descendente en bytes y desempate lexicográfico).
- Rechaza espacios en blanco dentro de la palabra (`UnexpectedWhitespace`).
- En cada posición intenta primero el prefijo más largo registrado en `inventory`; si ninguno coincide, reconoce las marcas IPA de acento `'ˈ'` (U+02C8 → `Stress::Primary`) y `'ˌ'` (U+02CC → `Stress::Secondary`), salvo que la marca estuviera registrada explícitamente en `inventory`. Las palabras de entrada (tanto en `tokenize_word` como en `Word::from_spaced`) no aceptan `.` como separador silábico manual (salvo que `.` se haya registrado explícitamente vía API de `Inventory`), ya que las sílabas se calculan automáticamente a partir de los segmentos.
- Como en IPA la marca precede a la sílaba, el acento se asigna al **siguiente segmento silábico** (`bundle.syllabic == true`), salteando los no silábicos intermedios: `ˈvita` acentúa `i` y `tʰeˈkʰaːs` acentúa `aː`. Poner la marca justo antes de la vocal (`vˈita`) da el mismo resultado.
- Errores estructurados en `TokenizeError` (con `offset` en bytes y `column` 1-based en escalares Unicode, implementando `Display` y `std::error::Error`): `UnknownSegment`, `UnexpectedWhitespace`, `DuplicateStressMarker` (otra marca antes de llegar a un segmento silábico) y `DanglingStressMarker` (la palabra termina sin un segmento silábico después de la marca).
- La entrada vacía `""` produce `Ok(Word::new(vec![]))`.
- **Limitación conocida**: el *munch* es voraz y sin *backtracking*. Con el inventario `{a, ab, bc}`, `abc` falla en `c` aunque `a` + `bc` sería una segmentación válida.

### Ejemplo completo en DSL
```text
// Inventario mínimo
segment p = [stop, bilabial, -voiced]
segment b = [stop, bilabial, +voiced]
segment t = [stop, alveolar, -voiced]
segment d = [stop, alveolar, +voiced]
segment r = [rhotic, alveolar, +voiced]
segment s = [fricative, alveolar, -voiced]
segment a = [vowel, low, central]
segment aː = [vowel, low, central, +long]
segment e = [vowel, mid-high, front]
segment m = [nasal, bilabial, +voiced]

class V = { a, aː, e }
class C = { p, b, t, d, r, s, m }

rule final_m_loss "Final -m deletion":
  m > ∅ / _ #

rule intervocalic_voicing (simultaneous):
  [-voiced, +stop] > [+voiced] / V _ V

// Regla 2 -> 2 (metátesis)
rule metathesis_rt:
  r t > $2 $1

// Regla 2 -> 1 (alargamiento compensatorio)
rule comp_lengthening:
  V s > $1[+long] / _ C
```

### Ejemplo de árbol de dialectos en DSL (Hito 3)
```text
// Inventario omitido (p, pʰ, t, tʰ, k, kʰ, s, h, r, n, a, aː, e, eː, i, o, u):
// la versión completa está en tests/dialect_tree.rs.
class V = { a, aː, e, eː, i, o, u }

stage pie "Proto-Indo-European" {}

stage proto_greek "Proto-Greek" from pie {
  rule grassmann (left-to-right):
    [+stop, +aspirated] > [-aspirated] / _ [-aspirated]* [+aspirated]

  rule s_debuccalization:
    s > h / # _ V
}

// El ático y el jónico comparten la elevación aː > eː; el ático la revierte tras r.
stage attic "Attic Greek" from proto_greek {
  rule a_raising:
    aː > eː

  rule alpha_purum "Attic alpha purum":
    eː > aː / r _
}

stage ionic "Ionic Greek" from proto_greek {
  rule a_raising:
    aː > eː
}
```

### Ejemplo de extensiones en DSL (Hito 5)
```text
// Diptongación sensible al acento con preservación de foco prosódico
rule open_mid_diphthongization:
  ɛ[+stressed] > j e[+stressed]

// Asimilación nasal homorgánica de punto de articulación con variable α
rule nasal_place_assimilation:
  [nasal] > [αplace] / _ [stop, αplace]

// Síncopa / debilitamiento con entornos múltiples y elemento opcional
rule unstressed_syncope:
  V[-stressed] > ∅ / C (r) _ C V | V C _ C #
```

### Ejemplo de estructura silábica y asignación de acento en DSL (Hito 8)
```text
// Configuración silábica para latín/romance (ataques de 1 consonante u obstruyente + líquida)
syllable {
  onset: C | O L
}

// Diptongación en sílaba abierta pre-consonántica usando frontera silábica `.`
// (`_ .` coincide con cualquier sílaba abierta, incluidos hiato y final de palabra; `_ . C` exige consonante siguiente)
rule open_e_diph:
  ɛ[+stressed] > j ɛ[+stressed] / _ . C

// Ley de la penúltima del latín clásico expresada con reglas estándar, `.` y peso silábico
rule stress_reset:
  [+syllabic, +stressed] > [-stressed]

rule stress_monosyllable:
  [+syllabic] > [+stressed] / # C* _ C* #

rule stress_disyllable:
  [+syllabic] > [+stressed] / # C* _ C* . C* [+syllabic] C* #

rule stress_heavy_penult:
  [+syllabic, +heavy] > [+stressed] / _ C* . C* [+syllabic] C* #

rule stress_antepenult:
  [+syllabic] > [+stressed] / _ C* . C* [+syllabic, -heavy] C* . C* [+syllabic] C* #
```

## Reconstrucción comparativa (`src/comparative/`, Hitos 6–7)

### Principios y organización
- Módulo público `src/comparative/` reexportado desde `src/lib.rs`, estrictamente `std`-only y determinista (`BTreeMap`, `BTreeSet`, `Vec`).
- **Aritmética entera exacta**: toda distancia, costo de alineamiento, comparación de promedios en árboles guía, parsimonia de Sankoff y ranking de reconstrucción opera con enteros sin signo (`u32`, `u64`, `u128`) y sumas saturantes donde corresponda, evitando por completo el punto flotante (`f32`/`f64`), el redondeo y `NaN`.
- Submódulos internos:
  - `error.rs`: `ComparativeError` (`Display` + `std::error::Error`).
  - `distance.rs`: `DistanceWeights`, `manner_distance`, `feature_distance`, `segment_distance`.
  - `align.rs`: `AlignedPair`, `PairwiseAlignment`, `CognateSet`, `MultiAlignment`, `align_pair`, `align_cognates`.
  - `correspondence.rs`: `WordPosition`, `SegmentContext`, `CorrespondenceConfig`, `CorrespondenceOccurrence`, `CorrespondenceEntry`, `CorrespondenceTable`, `extract_correspondences`.
  - `verify.rs`: `ProtoHypothesis`, `VerifyConfig`, `ReflexComparison`, `ProtoVerification`, `BatchVerification`, `verify_proto`, `verify_proto_batch`.
  - `reconstruct.rs` (Hito 7): `ReconstructConfig`, `ColumnCandidate`, `ColumnReconstruction`, `ReconstructedCandidate`, `ProtoReconstruction`, `BatchReconstruction`, `reconstruct_parsimony`, `reconstruct_guided`, `reconstruct_batch_parsimony`, `reconstruct_batch_guided`.

### Distancia fonológica (`src/comparative/distance.rs`)
- **`DistanceWeights` (`Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`, `Default`)**:
  ```rust
  pub struct DistanceWeights {
      pub gap_penalty: u32,             // por defecto: 10
      pub vowel_consonant_penalty: u32, // por defecto: 20
      pub place_step: u32,              // por defecto: 1
      pub place_missing: u32,           // por defecto: 4
      pub height_step: u32,             // por defecto: 2
      pub height_missing: u32,          // por defecto: 4
      pub backness_step: u32,           // por defecto: 2
      pub backness_missing: u32,        // por defecto: 4
      pub voiced: u32,                  // por defecto: 2
      pub aspirated: u32,               // por defecto: 2
      pub palatalized: u32,             // por defecto: 2
      pub labialized: u32,              // por defecto: 2
      pub rounded: u32,                 // por defecto: 2
      pub syllabic: u32,                // por defecto: 4
      pub long: u32,                    // por defecto: 1
      pub stress: u32,                  // por defecto: 0
  }
  ```
- **Tabla simétrica de distancia de modo (`manner_distance(a: Manner, b: Manner, weights: &DistanceWeights) -> u32`)**:
  - Igual `Manner`: `0`.
  - Obstruyentes entre sí: `Stop`↔`Affricate` = `2`, `Affricate`↔`Fricative` = `2`, `Stop`↔`Fricative` = `4`.
  - Consonantes sonorantes entre sí: `Lateral`↔`Rhotic` = `3`, `Lateral`↔`Approximant` = `4`, `Rhotic`↔`Approximant` = `4`, `Nasal`↔`Lateral` = `5`, `Nasal`↔`Rhotic` = `5`, `Nasal`↔`Approximant` = `6`.
  - Obstruyente (`Stop`, `Fricative`, `Affricate`) ↔ consonante sonorante (`Nasal`, `Lateral`, `Rhotic`, `Approximant`): `8`.
  - `Vowel` ↔ `Approximant` (deslizantes `j`/`w` frente a vocales altas): `6`.
  - `Vowel` ↔ consonante no aproximante (`Stop`, `Fricative`, `Affricate`, `Nasal`, `Lateral`, `Rhotic`): `weights.vowel_consonant_penalty` (por defecto `20 >= 2 * gap_penalty`, de modo que el alineamiento prefiere huecos antes que forzar una consonante no silábica contra una vocal; para consonantes silábicas como `n̩`, al no sumarse `weights.syllabic`, el costo `20` empata con dos huecos y prevalece `diag`).
- **Cálculo de `feature_distance(a: &FeatureBundle, b: &FeatureBundle, weights: &DistanceWeights) -> u32`**:
  - Suma (con `saturating_add`):
    1. `manner_distance(a.manner, b.manner, weights)`.
    2. `place`: si ambos son `Some(p1), Some(p2)`, suma `|rank(p1) - rank(p2)| * weights.place_step` (usando el orden anteroposterior del enum `Place`: `Bilabial = 0` .. `Glottal = 9`); si solo uno es `Some`, suma `weights.place_missing` cuando ninguno tiene `Manner::Vowel` y `0` si alguno es `Manner::Vowel` (la diferencia consonante/vocal ya se contabiliza en modo y silabicidad); si ambos son `None`, suma `0`.
    3. `height`: si ambos son `Some(h1), Some(h2)`, `|rank(h1) - rank(h2)| * weights.height_step` (`High = 0` .. `Low = 3`); si solo uno es `Some` y ambos son `Manner::Vowel`, suma `weights.height_missing`; en caso contrario `0`.
    4. `backness`: si ambos son `Some(b1), Some(b2)`, `|rank(b1) - rank(b2)| * weights.backness_step` (`Front = 0` .. `Back = 2`); si solo uno es `Some` y ambos son `Manner::Vowel`, suma `weights.backness_missing`; en caso contrario `0`.
    5. Por cada rasgo booleano en que `a` y `b` difieran, suma su peso (`voiced`, `aspirated`, `palatalized`, `labialized`, `rounded`, `syllabic`, `long`).
  - Propiedades garantizadas: no negatividad, simetría (`feature_distance(a, b, w) == feature_distance(b, a, w)`) e identidad (`feature_distance(a, a, w) == 0`).
- **`segment_distance(a: &Segment, b: &Segment, weights: &DistanceWeights) -> u32`**:
  - `feature_distance(&a.bundle, &b.bundle, weights).saturating_add(if a.stress == b.stress { 0 } else { weights.stress })`. Con el valor por defecto `weights.stress == 0`, el alineamiento depende únicamente de `FeatureBundle`, aunque puede activarse peso prosódico configurando `DistanceWeights`.

### Alineamiento determinista de cognados (`src/comparative/align.rs`)
- **Alineamiento por pares (`align_pair`)**:
  - `AlignedPair { pub left: Option<Segment>, pub right: Option<Segment> }` (nunca `(None, None)`).
  - `PairwiseAlignment`: almacena `columns: Vec<AlignedPair>` y `cost: u64`; expone `columns()`, `cost()`, `len()` e `is_empty()`.
  - `align_pair(left: &Word, right: &Word, weights: &DistanceWeights) -> PairwiseAlignment`: Needleman-Wunsch global de minimización de costo en tiempo y espacio $O(|left| \cdot |right|)$ sobre tabla `u64`:
    - Casos base: `dp[0][0] = 0`, `dp[i][0] = i * gap_penalty`, `dp[0][j] = j * gap_penalty`.
    - Transición en `(i, j)` (`i >= 1, j >= 1`): evalúa `diag = dp[i - 1][j - 1] + segment_distance(left[i - 1], right[j - 1], weights)`, `up = dp[i - 1][j] + gap_penalty` (hueco en `right`) y `left_move = dp[i][j - 1] + gap_penalty` (hueco en `left`).
    - **Desempate estrictamente determinista**: a igual costo mínimo, prevalece siempre `diag` > `up` > `left_move`.
- **Conjunto de cognados (`CognateSet`)**:
  - `CognateSet::new(id: impl Into<String>, forms: BTreeMap<String, Word>) -> Result<Self, ComparativeError>`.
  - Valida que `id` no sea vacío ni solo espacios (`EmptyCognateId`), que ningún nombre de variedad sea vacío ni solo espacios (`EmptyVarietyId`) y que existan al menos 2 variedades (`InsufficientVarieties`). Expone `id()` y `forms()`.
- **Alineamiento múltiple progresivo (`align_cognates`)**:
  - `MultiAlignment`: almacena `cognate_id: String`, `varieties: Vec<String>` (en orden lexicográfico estricto), `columns: Vec<Vec<Option<Segment>>>` (cada columna tiene longitud `varieties.len()` y contiene al menos un `Some`) y `cost: u64` (costo exacto *Sum-of-Pairs*). Expone `cognate_id()`, `varieties()`, `columns()`, `cost()`, `len()`, `is_empty()` y `row(variety) -> Option<Vec<Option<&Segment>>>`.
  - `align_cognates(set: &CognateSet, weights: &DistanceWeights) -> MultiAlignment`:
    1. Inicializa un perfil de 1 fila por cada variedad en orden lexicográfico.
    2. Calcula la matriz inicial de distancias por pares $D(u, v) = \text{align\_pair}(w_u, w_v, \text{weights}).\text{cost}()$ para todo $u < v$.
    3. En cada iteración fusiona el par de clústeres activos $(A, B)$ (con $\min(A) < \min(B)$) que minimiza la distancia media UPGMA $\frac{\sum_{u \in A, v \in B} D(u, v)}{|A| \cdot |B|}$, comparando promedios mediante **multiplicación cruzada exacta en `u128`** (`sum1 * (|A2| * |B2|) < sum2 * (|A1| * |B1|)`) sin punto flotante; ante empates gana el par lexicográficamente menor por `(min_variety(A), min_variety(B))`.
    4. La fusión de dos perfiles $A$ ($k_A$ filas) y $B$ ($k_B$ filas) ejecuta Needleman-Wunsch de perfil con costo **Sum-of-Pairs entero exacto**:
       - `diag(col_A, col_B)`: $\sum_{x \in col_A} \sum_{y \in col_B} c(x, y)$, donde $c(\text{Some}(a), \text{Some}(b)) = \text{segment\_distance}(a, b)$, $c(\text{Some}(\_), \text{None}) = c(\text{None}, \text{Some}(\_)) = \text{gap\_penalty}$ y $c(\text{None}, \text{None}) = 0$.
       - `up(col_A)`: $\text{non\_gaps}(col_A) \cdot k_B \cdot \text{gap\_penalty}$.
       - `left_move(col_B)`: $k_A \cdot \text{non\_gaps}(col_B) \cdot \text{gap\_penalty}$.
       - Mismo orden de desempate (`diag` > `up` > `left_move`). Tras fusionar, las filas se reordenan canónicamente por `variety_id`.
    5. Para 2 variedades, el algoritmo realiza una única fusión con $k_A = k_B = 1$ y coincide exactamente con `align_pair`.
    6. El `cost` final es el costo *Sum-of-Pairs* exacto sobre todos los pares no ordenados de variedades en todas las columnas del alineamiento resultante.

### Extracción de tablas de correspondencias sonoras (`src/comparative/correspondence.rs`)
- **`WordPosition` (`Copy`, `Eq`, `Ord`)**: `Initial`, `Medial`, `Final`, `Single` (posición de la columna dentro del alineamiento: `Single` si `len == 1`; `Initial` si `col == 0`; `Final` si `col + 1 == len`; `Medial` en otro caso).
- **`SegmentContext` (`Clone`, `Eq`, `Ord`)**: `{ pub left: Option<String>, pub right: Option<String> }` — vecinos fonológicos reales de una variedad en esa columna, saltando huecos de alineamiento (`None` indica borde de palabra `#`; los símbolos corresponden a `Segment::symbol`).
- **`CorrespondenceConfig` (`Copy`, `Eq`, `Default`)**:
  - `pub min_frequency: usize` (por defecto `2`; `0` es inválido y devuelve `ComparativeError::InvalidMinFrequency`).
  - `pub include_identity: bool` (por defecto `true`; cuando es `false`, excluye entradas donde todas las variedades presentan exactamente el mismo símbolo no hueco).
- **`CorrespondenceOccurrence`**: `{ pub cognate_id: String, pub column_index: usize, pub position: WordPosition, pub contexts: Vec<SegmentContext> }` (`contexts` en el mismo orden que `table.varieties()`).
- **`CorrespondenceEntry`**:
  - `pub reflexes: Vec<Option<String>>`: tupla de símbolos intrínsecos (`Segment::symbol`, ignorando acento para agrupar reflejos segmentales; `None` representa hueco `∅`) en el orden de `table.varieties()`.
  - `pub count: usize`: número total de ocurrencias de la tupla.
  - `pub is_identity: bool`: `true` si y solo si todos los elementos de `reflexes` son `Some(s)` con idéntico `s`.
  - `pub is_regular: bool`: `count >= min_frequency`.
  - `pub occurrences: Vec<CorrespondenceOccurrence>`: ordenadas deterministamente según el orden de entrada de los alineamientos y luego por `column_index` ascendente.
- **`CorrespondenceTable`**:
  - Almacena `varieties: Vec<String>`, `min_frequency: usize`, `total_cognates: usize`, `total_columns: usize` y `entries: Vec<CorrespondenceEntry>`.
  - Orden determinista de `entries`: frecuencia descendente (`Reverse(count)`) y desempate lexicográfico por `reflexes`.
  - Métodos de consulta: `varieties()`, `entries()`, `regular_entries()`, `irregular_entries()`, `non_identity_entries()`, `min_frequency()`, `total_cognates()`, `total_columns()`.
- **`extract_correspondences(alignments: &[MultiAlignment], config: &CorrespondenceConfig) -> Result<CorrespondenceTable, ComparativeError>`**:
  - Rechaza `config.min_frequency == 0` (`InvalidMinFrequency`), `alignments.is_empty()` (`EmptyAlignmentList`) y conjuntos de variedades distintos entre alineamientos (`MismatchedVarieties`, evitando confundir un ítem léxico ausente con una elisión fonológica `∅`).

### Verificación de protoformas contra un `DialectTree` (`src/comparative/verify.rs`)
- **`ProtoHypothesis`**:
  - `ProtoHypothesis::new(id: impl Into<String>, proto: Word, from_stage: Option<String>, attested: BTreeMap<String, Word>) -> Result<Self, ComparativeError>`.
  - Valida que `id` no sea vacío (`EmptyHypothesisId`), que `from_stage` (si es `Some`) y todos los nombres de etapa en `attested` no sean vacíos (`EmptyVarietyId`), y que `attested` tenga al menos una etapa atestiguada (`EmptyAttestedSet`).
- **`VerifyConfig` (`Copy`, `Eq`, `Default`)**:
  - `pub weights: DistanceWeights` (por defecto `DistanceWeights::default()`).
  - `pub ignore_stress: bool` (por defecto `false`: la coincidencia exacta exige igualdad completa incluyendo `Stress`; cuando es `true`, la comparación ignora `Stress` y el alineamiento usa peso de acento `0`).
- **`ReflexComparison`**:
  - `pub stage_id: String`
  - `pub predicted: Word`
  - `pub attested: Word`
  - `pub exact_match: bool` (`predicted == attested` si `!ignore_stress`, o igualdad de símbolos/rasgos ignorando acento si `ignore_stress`)
  - `pub segmental_match: bool` (igualdad de `symbol` y `bundle` ignorando `stress`, útil para detectar rápidamente discrepancias puramente prosódicas)
  - `pub alignment: PairwiseAlignment` (alineamiento de `predicted` contra `attested`)
  - `pub distance: u64` (`alignment.cost()`)
- **`ProtoVerification`**:
  - `pub id: String`, `pub proto: Word`, `pub from_stage: String` (resuelto a `tree.root_id()` si `hypothesis.from_stage` era `None`), `pub comparisons: BTreeMap<String, ReflexComparison>`, `pub matched_count: usize`, `pub total_count: usize`, `pub total_distance: u64`.
  - Método `all_matched(&self) -> bool` (`matched_count == total_count`).
- **`BatchVerification`**:
  - `pub results: Vec<ProtoVerification>`, `pub total_hypotheses: usize`, `pub matched_hypotheses: usize`, `pub total_reflexes: usize`, `pub matched_reflexes: usize`, `pub total_distance: u64`, más `all_matched(&self) -> bool`.
- **`verify_proto` y `verify_proto_batch`**:
  - Valida que `resolved_from` (`from_stage` o `tree.root_id()`) y cada etapa de `hypothesis.attested` existan en `tree` (`UnknownStage`) y pertenezcan al subárbol de `resolved_from` (`StageNotDescendant`).
  - Deriva mediante `tree.derive_stages(&hypothesis.proto, hypothesis.from_stage(), &target_stages, inventory)` (Hito 7), evaluando **únicamente** los ancestros necesarios de las etapas atestiguadas: si `from_stage` es `None` o coincide con `tree.root_id()`, aplica también eventuales reglas de la raíz; si `from_stage` es una etapa intermedia, trata `proto` como forma ya producida al finalizar `from_stage` sin re-aplicar sus reglas. Así, un fallo de inventario en una rama no atestiguada no aborta la verificación.
  - Cualquier fallo del motor al derivar una etapa atestiguada (o alguno de sus ancestros) se envuelve en `ComparativeError::Engine { hypothesis_id, source }`, manteniendo intacta la semántica de error de `verify_proto` y `verify_proto_batch`.

### Reconstrucción automática de protoformas (`src/comparative/reconstruct.rs`, Hito 7)
- **Configuración (`ReconstructConfig`, `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`, `Default`)**:
  ```rust
  pub struct ReconstructConfig {
      pub weights: DistanceWeights,          // por defecto: DistanceWeights::default()
      pub top_candidates_per_column: usize,  // por defecto: 4 (>= 1)
      pub beam_width: usize,                 // por defecto: 32 (>= 1)
      pub max_results: usize,                // por defecto: 5 (>= 1)
      pub allow_epenthesis: bool,            // por defecto: true
      pub refine: bool,                      // por defecto: true (solo en modo guiado)
      pub max_refinement_steps: usize,       // por defecto: 3
      pub max_refinement_neighbors: usize,   // por defecto: 6 (>= 1 cuando refine == true)
      pub ignore_stress: bool,               // por defecto: false (solo en modo guiado)
  }
  ```
  - Validación de configuración: `top_candidates_per_column == 0`, `beam_width == 0`, `max_results == 0` o `(refine && max_refinement_neighbors == 0)` devuelven `ComparativeError::InvalidReconstructConfig(String)`. Un inventario sin segmentos devuelve `ComparativeError::EmptyInventory`.
- **Estructuras de resultado**:
  - `ColumnCandidate`: `{ pub segment: Option<Segment>, pub cost: u64, pub exact_matches: usize }` (`segment == None` representa ausencia en la protoforma / epéntesis posterior en hijas).
  - `ColumnReconstruction`: `{ pub column_index: usize, pub reflexes: Vec<Option<Segment>>, pub candidates: Vec<ColumnCandidate> }` (`reflexes` en el mismo orden que `alignment.varieties()`; `candidates` contiene los mejores hasta `top_candidates_per_column` candidatos ordenados).
  - `ReconstructedCandidate`: `{ pub proto: Word, pub parsimony_cost: u64, pub verification: Option<ProtoVerification>, pub refined: bool }`.
  - `ProtoReconstruction`: `{ pub cognate_id: String, pub from_stage: Option<String>, pub alignment: MultiAlignment, pub columns: Vec<ColumnReconstruction>, pub candidates: Vec<ReconstructedCandidate>, pub discarded_candidates: usize }`, con método `best(&self) -> Option<&ReconstructedCandidate>`.
  - `BatchReconstruction`: `{ pub results: Vec<ProtoReconstruction>, pub total_sets: usize, pub exact_matches: usize, pub total_distance: u64 }` (en modo guiado, `exact_matches` cuenta conjuntos cuyo `best()` cumple `verification.all_matched()` y `total_distance` suma `best().verification.total_distance`; en modo parsimonia sin árbol, `exact_matches == 0` y `total_distance` suma `best().parsimony_cost`).
- **Inferencia determinista de acento por columna**:
  - Para cada candidato `Some(seg)` de una columna, se cuentan las frecuencias de `Stress::Unstressed`, `Stress::Secondary` y `Stress::Primary` entre los segmentos presentes (`Some`) de esa columna.
  - Si `!seg.bundle.syllabic` y ningún reflejo no silábico de la columna está acentuado, el segmento recibe `Stress::Unstressed`.
  - En caso contrario, gana el `Stress` más frecuente entre los presentes; ante empate de frecuencia máxima prevalece `Unstressed` > `Secondary` > `Primary` (política conservadora que evita duplicar acentos primarios ante un desplazamiento prosódico entre 2 variedades).
- **Costo entero por columna y orden de `ColumnCandidate`**:
  - Sea $\Sigma$ el espacio de estados candidatos de columna: todos los segmentos del `Inventory` (en orden lexicográfico por símbolo, con el acento inferido de la columna) unidos a `{None}` cuando `config.allow_epenthesis == true`.
  - **Sin árbol (`reconstruct_parsimony`) — centroide plano de rasgos**:
    - Para `Some(s)`: $\sum_{r \in col} c(s, r)$ con `saturating_add` en `u64`, donde $c(s, \text{Some}(r)) = \text{segment\_distance}(s, r, w)$ y $c(s, \text{None}) = w.\text{gap\_penalty}$.
    - Para `None`: $\sum_{r \in col, r = \text{Some}(\_)} w.\text{gap\_penalty}$.
  - **Con `DialectTree` (`reconstruct_guided`) — parsimonia exacta de Sankoff en `u64`**:
    - Se restringe `tree` al subárbol enraizado en `resolved_from` formado por los ancestros de las variedades presentes en `set.forms()` (validando previamente `UnknownStage` y `StageNotDescendant`).
    - Sea $\Sigma_{\text{all}} = \text{Inventory} \cup \{\text{None}\}$ el espacio completo de estados de la DP (incluyendo siempre `None` para modelar elisiones en ramas descendientes, incluso si `config.allow_epenthesis == false`). Costo simétrico de transición $C(x, y)$ entre estados $x, y \in \Sigma_{\text{all}}$: $C(\text{Some}(a), \text{Some}(b)) = \text{feature\_distance}(a, b, w)$, $C(\text{Some}(\_), \text{None}) = C(\text{None}, \text{Some}(\_)) = w.\text{gap\_penalty}$, $C(\text{None}, \text{None}) = 0$.
    - Recorrido *bottom-up* en postorden determinista:
      - En un nodo hoja atestiguado $u$ con reflejo $r_u$: $S[u][x] = 0$ si $x = r_u$ (comparando símbolo/ausencia) y $\infty$ (`u64::MAX`) en otro caso.
      - En un nodo interno $u$ con hijos activos $v_1, \dots, v_m$:
        $$S[u][x] = \text{attested\_cost}(u, x) + \sum_{k=1}^{m} \min_{y \in \Sigma_{\text{all}}} \bigl( C(x, y) + S[v_k][y] \bigr)$$
        con suma saturante en `u64` tratando `u64::MAX` como $\infty$ (si $u$ también está atestiguado directamente con reflejo $r_u$, $\text{attested\_cost}(u, x) = C(x, r_u)$; si no, `0`).
    - El costo de cada candidato $x \in \Sigma$ en la columna es $S[\text{resolved\_from}][x]$ (si `config.allow_epenthesis == false`, `None` no se propone en `resolved_from`, aunque sigue permitido en nodos descendientes; cuando todas las variedades cuelgan directamente de `resolved_from` y `weights.stress == 0` —valor por defecto— o los reflejos de la columna comparten acento, el costo coincide exactamente con el centroide plano; con subgrupos anidados evita que una rama con más hojas sobre-pese el voto).
  - **Orden canónico de `ColumnCandidate`**:
    1. `cost` ascendente (`u64`).
    2. `exact_matches` descendente (`usize`: cantidad de variedades con el mismo símbolo, o hueco si `None`).
    3. `segment.is_some()` antes que `None`.
    4. Símbolo lexicográfico ascendente (`symbol`).
    Se conservan los primeros `top_candidates_per_column` candidatos por columna.
- **Generación *beam* determinista de hipótesis**:
  - Inicia con una única secuencia parcial vacía de costo `0`.
  - Por cada columna `0..alignment.len()`, expande cada estado del *beam* con cada candidato de la columna (añadiendo `seg` si es `Some`, o manteniendo el prefijo si es `None`, acumulando `cost` con `saturating_add`), deduplica palabras idénticas conservando el menor costo acumulado (`BTreeMap<Word, u64>`), ordena y trunca a `config.beam_width`.
  - El desempate de longitud en el *beam* coincide con el modo activo: en `reconstruct_parsimony` prioriza `word.len()` **descendente** (`cost asc, len desc, to_spaced asc`, coherente con `Some` antes que `None` en cada columna y con la asimetría fonológica pérdida > epéntesis); en `reconstruct_guided` prioriza `word.len()` **ascendente** (`cost asc, len asc, to_spaced asc`).
  - **Garantía de protoforma no vacía en parsimonia**: en `reconstruct_parsimony`, siempre que `!alignment.is_empty()` (al menos una variedad tiene segmentos), se descartan las protoformas vacías (`proto.is_empty()`). Si un parámetro restrictivo como `top_candidates_per_column == 1` dejara solo la palabra vacía en el *beam*, se recurre deterministamente al candidato `Some` de menor costo entero entre las columnas del alineamiento (con desempate canónico).
- **Evaluación y refinamiento local guiado por `DialectTree` (`reconstruct_guided`)**:
  - Construye un `ProtoHypothesis` por cada candidato del *beam* y lo evalúa con `verify_proto` (usando `from_stage`, `config.weights` y `config.ignore_stress`). Si `verify_proto` devuelve `Err(ComparativeError::Engine { .. })`, el candidato se descarta incrementando `discarded_candidates` sin abortar el resto.
  - Para que `parsimony_cost` sea directamente comparable en una única escala entre candidatos del *beam* y refinados, en `reconstruct_guided` todos los candidatos evaluados registran `parsimony_cost` como la suma exacta de alineamientos por pares $\sum_{w \in \text{attested}} \text{align\_pair}(\text{proto}, w, w_{\text{eff}}).\text{cost}()$ (mientras Sankoff guía la selección de candidatos por columna y el *beam*).
  - **Refinamiento local acotado** (cuando `config.refine == true`, `config.max_refinement_steps > 0` y ningún candidato del *beam* logró `total_distance == 0 && all_matched()`):
    - Lleva un `BTreeSet<Word>` de protoformas ya evaluadas y otro de semillas ya expandidas para no repetir derivaciones.
    - **Pasada inicial de des-epéntesis** (cuando `config.allow_epenthesis == true`): si ningún candidato del *beam* logró `total_distance == 0` con coincidencia exacta, prueba eliminar 1 posición sobre cada candidato superviviente del *beam* (compensando de forma general el caso en que todas las hijas comparten una diptongación o prótesis y `None` no pudo entrar en los top candidatos de esa columna, p. ej. `*pˈɛtra` / `*pˈɛdra` a partir de `pjˈɛrə / pjˈedra`).
    - A continuación, si todavía no se alcanzó `total_distance == 0` con coincidencia exacta, ejecuta hasta `config.max_refinement_steps` rondas de descenso determinista. En cada ronda selecciona hasta dos semillas no expandidas: el mejor candidato no expandido según el ranking guiado y el mejor candidato no expandido según `parsimony_cost`.
    - Para cada semilla genera vecinos a 1 edición de `seed.proto`:
      1. **Sustitución**: para cada posición `i`, sustituye `seed.proto[i]` por cada uno de los `config.max_refinement_neighbors` segmentos distintos más cercanos del `Inventory` según `(feature_distance asc, symbol asc)`. Conserva `seed.proto[i].stress`, salvo cuando un segmento silábico (`syllabic == true`) se sustituye por uno no silábico (`syllabic == false`), en cuyo caso asigna `Stress::Unstressed` (evitando fabricar segmentos no silábicos acentuados que no redondean con `tokenize_word`).
      2. **Borrado** (si `config.allow_epenthesis && seed.proto.len() > 1`): elimina el segmento en la posición `i`.
      3. **Ajuste de acento** (si `!config.ignore_stress`): para cada posición silábica `i`, prueba alternar entre `Stress::Primary` y `Stress::Unstressed`, y además mover un `Stress::Primary` existente hacia la posición `i` (recupera desplazamientos prosódicos).
    - Cada vecino nuevo se evalúa con `verify_proto` (tolerando y contando `EngineError` en `discarded_candidates`), calcula `parsimony_cost` en la misma escala de alineamientos por pares y se marca con `refined = true`.
    - El bucle termina antes de agotar `max_refinement_steps` en cuanto se alcanza `total_distance == 0` con coincidencia exacta en todas las etapas atestiguadas o no quedan semillas sin expandir.
    - **Alcance de la búsqueda**: la reconstrucción guiada es una búsqueda heurística acotada y determinista que no garantiza hallar el óptimo global (por ejemplo, no prueba inserciones de nuevos segmentos si todas las lenguas hijas perdieron completamente un segmento que ninguna conserva, y el *beam* acotado o el refinamiento a 1 edición pueden quedar en mínimos locales ante cambios encadenados).
- **Ranking final determinista** (se devuelven hasta `config.max_results` candidatos disponibles; sin refinamiento, el total disponible está acotado por `beam_width` y por el producto de candidatos por columna):
  - En **`reconstruct_guided`**:
    1. `verification.total_distance` ascendente (`u64`).
    2. `verification.matched_count` descendente (`usize`).
    3. `parsimony_cost` ascendente (`u64`).
    4. `proto.len()` ascendente (`usize`, navaja de Ockham frente a segmentos gratuitos borrados por una ley como `h > ∅`).
    5. `proto.to_spaced()` ascendente.
  - En **`reconstruct_parsimony`**:
    1. `parsimony_cost` ascendente (`u64`).
    2. `proto.len()` **descendente** (`usize`, preferencia de pérdida sobre epéntesis).
    3. `proto.to_spaced()` ascendente.
- **Funciones públicas**:
  - `reconstruct_parsimony(set: &CognateSet, inventory: &Inventory, config: &ReconstructConfig) -> Result<ProtoReconstruction, ComparativeError>`
  - `reconstruct_guided(set: &CognateSet, tree: &DialectTree, inventory: &Inventory, from_stage: Option<&str>, config: &ReconstructConfig) -> Result<ProtoReconstruction, ComparativeError>`
  - `reconstruct_batch_parsimony(sets: &[CognateSet], inventory: &Inventory, config: &ReconstructConfig) -> Result<BatchReconstruction, ComparativeError>`
  - `reconstruct_batch_guided(sets: &[CognateSet], tree: &DialectTree, inventory: &Inventory, from_stage: Option<&str>, config: &ReconstructConfig) -> Result<BatchReconstruction, ComparativeError>`

### Errores (`ComparativeError`)
Implementa `Display` y `std::error::Error` (exponiendo `source()` para `Engine`):
- `EmptyCognateId`: `CognateSet` con `id` vacío o solo espacios.
- `EmptyVarietyId`: identificador de variedad vacío o solo espacios.
- `InsufficientVarieties { cognate_id: String, count: usize }`: `CognateSet` con menos de 2 variedades.
- `EmptyAlignmentList`: `extract_correspondences` invocado sin alineamientos.
- `InvalidMinFrequency`: `CorrespondenceConfig::min_frequency == 0`.
- `MismatchedVarieties { cognate_id: String, expected: Vec<String>, found: Vec<String> }`: alineamientos con distintos conjuntos de variedades en `extract_correspondences`.
- `EmptyHypothesisId`: `ProtoHypothesis` con `id` vacío o solo espacios.
- `EmptyAttestedSet { hypothesis_id: String }`: `ProtoHypothesis` sin formas atestiguadas.
- `UnknownStage { stage_id: String }`: `from_stage` o etapa atestiguada inexistente en el `DialectTree`.
- `StageNotDescendant { from_stage: String, target_stage: String }`: etapa atestiguada fuera del subárbol de `from_stage`.
- `Engine { hypothesis_id: String, source: EngineError }`: fallo al derivar la protoforma en el árbol.
- `EmptyInventory` (Hito 7): reconstrucción invocada con un `Inventory` sin segmentos.
- `InvalidReconstructConfig(String)` (Hito 7): parámetro de `ReconstructConfig` fuera de rango (p. ej. `0` en `top_candidates_per_column`, `beam_width`, `max_results`, o `max_refinement_neighbors` con `refine == true`).

## Interfaz CLI y formatos de exportación (`src/cli/`)

### Dependencias y arquitectura
- `clap` (4.x con la feature `derive`, compatible con MSRV 1.88) es la única dependencia externa en `Cargo.toml`.
- `src/phonology/`, `src/engine/`, `src/dsl/` y `src/comparative/` siguen siendo 100 % `std`-only y nunca importan `clap`.
- `src/cli/` vive como módulo del binario (`mod cli;` en `src/main.rs`) para que la librería (`src/lib.rs`) no exponga tipos de `clap`.
- Los lints de `Cargo.toml` (`unsafe_code = "forbid"`, `unwrap_used = "deny"`, `expect_used = "deny"`, `panic = "deny"`) aplican también a `src/cli/` y `src/main.rs`.
- Submódulos en `src/cli/`:
  - `args.rs`: definición de comandos y flags con `clap::Parser` / `clap::Subcommand` / `clap::ValueEnum`.
  - `error.rs`: enum `CliError` que implementa `Display` y `std::error::Error`.
  - `format.rs`: formateadores puros para `text`, `markdown` y JSON RFC 8259 determinista escrito a mano (sin `serde` ni `serde_json`).
  - `mod.rs`: lectura de entradas, despacho de subcomandos y escritura de salida.

### Subcomandos y argumentos

#### Opciones y entradas comunes (`run`, `trace`, `compare`)
- `<RULES>`: ruta al archivo DSL en UTF-8 NFC (o `-` para leer el archivo DSL desde `stdin`). Debe declarar al menos un `segment`; si el inventario resultante está vacío, devuelve `CliError::EmptyInventory`.
- `[WORDS]...`: palabras posicionales a derivar.
- `-w, --words <PATH>`: archivo de texto UTF-8 con una palabra por línea (o `-` para leer desde `stdin`, en cuyo caso devuelve `CliError::StdinConflict` si `<RULES>` también es `-`; se elimina un eventual BOM UTF-8 `U+FEFF` inicial, se recortan espacios iniciales/finales y se ignoran líneas vacías y comentarios que comienzan con `//` o `#` tras recortar espacios). Es mutuamente excluyente con `[WORDS]...` (`clap` `conflicts_with`).
- **Entrada por `stdin`**: si no se pasan ni `[WORDS]...` ni `--words`, la CLI lee las palabras desde `stdin` aplicando las mismas reglas de filtrado por línea (salvo que `<RULES>` sea `-`, en cuyo caso devuelve `CliError::StdinConflict`).
- `--spaced`: parsea cada palabra con `Word::from_spaced` y formatea todas las palabras de salida (`input`, `output`, `before`, `after`, `outcomes`) con `Word::to_spaced`. Sin `--spaced`, parsea con `tokenize_word` y formatea con `Word::to_compact`.
- `-f, --format <text|markdown|json>` (por defecto: `text`): formato de exportación.
- `-o, --output <PATH>`: escribe el resultado UTF-8 al archivo indicado en lugar de `stdout`.

#### `phonengine run <RULES> [--stage <STAGE_ID>] [--spaced] [-f <FORMAT>] [-o <PATH>] [-w <PATH> | WORDS...]`
- Ejecuta las reglas sobre cada palabra y muestra la forma final (en `json` incluye además `rules_fired`, el arreglo ordenado de `rule_id` disparados).
- Si `<RULES>` define un `DialectTree` (bloques `stage`), `--stage <STAGE_ID>` es obligatorio (`CliError::MissingStage`); deriva la ruta raíz → `<STAGE_ID>` mediante `DialectTree::derive_stage`.
- Si `<RULES>` define reglas planas de nivel superior y se pasa `--stage`, devuelve `CliError::UnexpectedStage`.

#### `phonengine trace <RULES> [--stage <STAGE_ID>] [--spaced] [-f <FORMAT>] [-o <PATH>] [-w <PATH> | WORDS...]`
- Misma validación de `--stage` que `run` (`MissingStage` / `UnexpectedStage`).
- Muestra los pasos efectivos (`word_after != word_before`, omitiendo emparejamientos vacuos). Cuando el programa define bloques `stage`, agrupa los pasos por etapa cronológica (`StageTrace`) a lo largo de la ruta raíz → `<STAGE_ID>`.

#### `phonengine compare <RULES> [--stages <ID1,ID2,...>] [--spaced] [-f <FORMAT>] [-o <PATH>] [-w <PATH> | WORDS...]`
- Exige que `<RULES>` defina bloques `stage` (`CliError::CompareRequiresDialectTree` si solo hay reglas planas).
- `--stages` acepta nombres separados por comas y puede repetirse (`--stages attic,ionic` o `--stages attic --stages ionic`). Rechaza duplicados con `CliError::DuplicateStageSelection(String)` y etapas inexistentes en el árbol (incluido un identificador vacío como `--stages ""`) con `CliError::UnknownStage(String)`.
- Si se omite `--stages`, selecciona todas las etapas hoja del árbol (`TreeDerivation::leaf_outcomes()`) en orden lexicográfico determinista por `stage_id`.
- Evalúa cada palabra una única vez con `DialectTree::derive_stages` sobre las etapas seleccionadas (derivando únicamente los ancestros necesarios, sin ejecutar ramas no consultadas) y proyecta los resultados en el orden exacto de las etapas seleccionadas.

#### Formato TSV para tablas comparativas (`align --cognates`, `correspondences`, `verify`, `reconstruct --cognates`, Hitos 6–7)
- Archivo UTF-8 NFC (elimina un eventual BOM UTF-8 `U+FEFF` inicial).
- Ignora líneas vacías (o solo espacios) y comentarios que comienzan con `//` o `#` tras recortar espacios iniciales.
- La primera línea no comentada es la cabecera separada por tabulaciones (`\t`), recortando espacios laterales de cada celda (`trim()`). Rechaza nombres de columna vacíos o duplicados con `CliError::InvalidTable`.
- Debe contener **al menos una fila de datos** tras la cabecera (`CliError::InvalidTable` en la línea de cabecera si la tabla está vacía).
- Cada fila de datos debe tener exactamente la misma cantidad de columnas que la cabecera (`CliError::InvalidTable` con archivo y número de línea 1-based).
- En ambas tablas, la columna `id` no puede estar vacía ni repetirse entre filas (`CliError::InvalidTable` con archivo y número de línea). Asimismo, cualquier error de tokenización, parseo espaciado o validación por fila/celda se reporta como `CliError::InvalidTable` incluyendo archivo, línea y columna afectada.
- **Tabla de cognados** (`align --cognates`, `correspondences` y `reconstruct --cognates`): cabecera `id\t<var_1>\t<var_2>[\t<var_3>...]` (primera columna `id`, seguida de al menos 2 variedades distintas). Las celdas de variedad no pueden estar vacías ni ser `-` (`CliError::InvalidTable`, evitando confundir un dato léxico ausente con una elisión fonológica `∅`); cada celda se parsea con `tokenize_word` o `Word::from_spaced` si `--spaced`. En modo guiado de `reconstruct`, todas las columnas de variedad de la cabecera deben existir en el `DialectTree` y pertenecer al subárbol de `--from-stage` (`CliError::InvalidTable` en la línea de cabecera si alguna es desconocida o no descendiente).
- **Tabla de hipótesis** (`verify`): cabecera `id\tproto\t<stage_1>[\t<stage_2>...]` (primera columna `id`, segunda `proto`, seguidas de al menos 1 `stage_id` distinto). Todas las etapas de la cabecera deben existir en el `DialectTree` (`CliError::InvalidTable` en la línea de cabecera si alguna es desconocida, incluso si todas sus celdas están omitidas). La columna `proto` no puede estar vacía ni ser `-` (`CliError::InvalidTable`). En las columnas de etapa, una celda vacía o `-` omite esa etapa para esa hipótesis (si todas las etapas de una fila se omiten, devuelve `CliError::InvalidTable` con archivo y línea).

#### `phonengine align <RULES> [--cognates <PATH> | FORMS...] [--spaced] [-f <FORMAT>] [-o <PATH>]` (Hito 6)
- Usa el inventario de `<RULES>` (debe declarar al menos un `segment`; puede ser `-` para `stdin`).
- Acepta dos modos mutuamente excluyentes:
  - **Posicional (`FORMS...`)**: 2 o más formas (`CliError::InsufficientAlignForms` si hay menos de 2), agrupadas en un `CognateSet` con `id` fijo `"alignment"`. Admite pares `VARIETY=WORD` (rechazando variedades vacías o duplicadas con `CliError::InvalidAlignInput` / `CliError::DuplicateVariety`) o palabras sin prefijo `=` (a las que asigna etiquetas `w1`, `w2`, ... con relleno de ceros según la cantidad total —p. ej. `w01`..`w10` cuando hay 10 o más formas— para preservar el orden lexicográfico en `BTreeMap`); no se permite mezclar ambos estilos en la misma invocación y se rechazan formas vacías o `-` (`""`, `"-"`, `VARIETY=`, `VARIETY=-`) con `CliError::InvalidAlignInput`.
  - **Tabla TSV (`-c, --cognates <PATH>`)** o **`stdin`** (si no se pasan `FORMS...` ni `--cognates` y `<RULES>` no es `-`; de lo contrario `CliError::StdinConflict`).
- En la salida de `align` y en los alineamientos de `verify`, cada celda alineada se formatea como su símbolo precedido de `stress.ipa_marker()` cuando está acentuada (`ˈe`, `ˌo`), o `-` (en `text`/`markdown`) / `null` (en `json`) para huecos.

#### `phonengine correspondences <RULES> <COGNATES> [--min-freq <N>] [--no-identity] [--spaced] [-f <FORMAT>] [-o <PATH>]` (Hito 6)
- `<COGNATES>`: ruta a la tabla TSV de cognados (o `-` para leerla desde `stdin`; si `<RULES>` también es `-`, devuelve `CliError::StdinConflict`).
- `--min-freq <N>` (por defecto `2`): frecuencia mínima para marcar `is_regular = true` (`0` devuelve `CliError::Comparative(ComparativeError::InvalidMinFrequency)`).
- `--no-identity`: excluye correspondencias de identidad (`p : p : p`).
- Alinea cada conjunto de cognados con `align_cognates` (pesos por defecto) y extrae la tabla con `extract_correspondences`.

#### `phonengine verify <RULES> <HYPOTHESES> [--from-stage <STAGE_ID>] [--ignore-stress] [--check] [--spaced] [-f <FORMAT>] [-o <PATH>]` (Hito 6)
- Exige que `<RULES>` defina bloques `stage` (`CliError::VerifyRequiresDialectTree` si solo hay reglas planas).
- `<HYPOTHESES>`: ruta a la tabla TSV de hipótesis (o `-` para `stdin`, validando `CliError::StdinConflict`).
- `--from-stage <STAGE_ID>`: etapa ancestral de partida (por defecto la raíz del árbol).
- `--ignore-stress`: ignora diferencias de acento al determinar `exact_match`.
- `--check`: tras emitir el informe completo en el formato solicitado, sale con código `1` si alguna hipótesis presentó desajustes (`!batch.all_matched()`); sin `--check`, devuelve `0`.

#### `phonengine reconstruct <RULES> [--cognates <PATH> | FORMS...] [--from-stage <STAGE_ID>] [--top <N>] [--no-rules] [--no-refine] [--ignore-stress] [--spaced] [-f <FORMAT>] [-o <PATH>]` (Hito 7)
- Usa `<RULES>` (archivo DSL o `-` para `stdin`; exige al menos un `segment`).
- **Selección de modo**:
  - Si `<RULES>` define un `DialectTree` (bloques `stage`) y no se pasa `--no-rules`, corre en modo **guiado** (`reconstruct_batch_guided`).
  - Si `<RULES>` define reglas planas de nivel superior o se pasa `--no-rules`, corre en modo **parsimonia** (`reconstruct_batch_parsimony`) usando únicamente el inventario.
- **Modos de entrada** (mutuamente excluyentes, simétricos a `align`):
  - **Posicional (`FORMS...`)**: 2 o más formas (`CliError::InsufficientReconstructForms` si hay menos de 2), agrupadas en un `CognateSet` con `id` fijo `"reconstruction"`. En modo guiado exige pares `STAGE=WORD` (`CliError::InvalidReconstructInput` si se pasan formas sin etiquetar, sugiriendo usar `STAGE=WORD` o `--no-rules`); en modo parsimonia admite tanto `VARIETY=WORD` como palabras sin etiquetar (`w1`.. / `w01`.. con relleno de ceros). Rechaza mezcla de estilos, variedades vacías o duplicadas (`CliError::DuplicateVariety`) y formas vacías o `-` (`CliError::InvalidReconstructInput`).
  - **Tabla TSV (`-c, --cognates <PATH>`)** o **`stdin`** (si no se pasan `FORMS...` ni `--cognates` y `<RULES>` no es `-`; de lo contrario `CliError::StdinConflict`). Usa el mismo formato de tabla de cognados que `align --cognates` y `correspondences`.
- **Opciones**:
  - `--from-stage <STAGE_ID>`: etapa ancestral a reconstruir (por defecto la raíz del árbol en modo guiado).
  - `--top <N>` (por defecto `5`): máximo de candidatos devueltos por conjunto disponibles tras la búsqueda (`0` devuelve `CliError::InvalidReconstructInput`; sin refinamiento el máximo disponible queda acotado por `beam_width` y por el producto de candidatos por columna).
  - `--no-rules`: fuerza reconstrucción por parsimonia ignorando el `DialectTree`.
  - `--no-refine`: desactiva el refinamiento local determinista en modo guiado (`ReconstructConfig::refine = false`).
  - `--ignore-stress`: ignora diferencias de acento al verificar y rankear candidatos en modo guiado.
  - Combinar cualquiera de las opciones exclusivas de modo guiado (`--from-stage`, `--no-refine` o `--ignore-stress`) con `--no-rules` o con un archivo sin bloques `stage` devuelve `CliError::ReconstructGuidedOnlyOption(String)`.
  - `--spaced`, `-f <FORMAT>`, `-o <PATH>`: idénticos al resto de subcomandos.

### Formatos de salida (`text`, `markdown`, `json`)

#### 1. `text`
En todas las tablas alineadas de texto (`compare`, `align`, `correspondences` y alineamientos de `verify`), el ancho visual de cada celda se mide descontando marcas combinantes Unicode de ancho cero (`U+0300..=U+036F`, `U+1AB0..=U+1AFF`, `U+1DC0..=U+1DFF`, `U+20D0..=U+20FF`, `U+FE20..=U+FE2F`, como `n̥` o `r̥`) para mantener las columnas alineadas en terminal.
- **`run`**: una línea por palabra `<input> -> <output>` (si no hay palabras, salida vacía).
- **`trace` (reglas planas)**: para cada palabra (separadas por una línea en blanco si hay más de una):
  ```text
  <input> -> <output>
    [<rule_id>] <rule_name>: <before> -> <after>
  ```
  Si ningún paso cambió la palabra, imprime `  (no changes)` debajo de `<input> -> <output>`.
- **`trace` (con `--stage`)**: para cada palabra:
  ```text
  <input> -> <output> (stage: <target_stage>)
    stage <stage_id> (<stage_name>): <stage_input> -> <stage_output>
      [<rule_id>] <rule_name>: <before> -> <after>
  ```
  Si una etapa no tuvo cambios efectivos, imprime `    (no changes)` debajo de su cabecera.
- **`compare`**: tabla de texto alineada por columnas con cabecera `Input` seguida de cada `<stage_id>` seleccionado y un separador de guiones ajustado al ancho de cada columna (mínimo 3 guiones `---`), sin espacios finales sobrantes por línea aunque la última celda esté vacía (o salida vacía si no hay palabras).
- **`align`** (Hito 6): por cada conjunto de cognados (separados por una línea en blanco), encabezado `<id> (cost: <cost>)` seguido de una fila por variedad con columnas alineadas y `-` para huecos.
- **`correspondences`** (Hito 6): tabla alineada por columnas con cabecera `<var_1>  <var_2>  ...  Count  Regular  Cognates` (huecos como `-`, `Regular` como `yes`/`no`, lista ordenada y deduplicada de IDs de cognados separados por coma).
- **`verify`** (Hito 6, mejorado en Hito 7): por cada hipótesis, línea `[OK]` o `[MISMATCH]` con `<id>: *<proto> (from: <from_stage>, <matched>/<total>, distance: <d>)`, seguida de cada etapa atestiguada (`  <stage>: <predicted> == <attested> [ok]`, `  <stage>: predicted <predicted> != attested <attested> (stress mismatch, distance: <d>)` cuando `!exact_match && segmental_match`, o `  <stage>: predicted <predicted> != attested <attested> (distance: <d>)` en otro caso, con las dos filas alineadas debajo cuando no coinciden), y al final la línea resumen `Summary: <m>/<n> hypotheses matched, <mr>/<tr> reflexes matched, total distance: <d>`.
- **`reconstruct`** (Hito 7): por cada conjunto de cognados (separados por una línea en blanco):
  - En modo guiado: cabecera `<id> (mode: guided, from: <from_stage>, alignment cost: <cost>)` seguida de cada candidato numerado `  <rank>. *<proto> (distance: <d>, matched: <m>/<t>, parsimony: <p>[, refined])` (o `  (no valid candidates)` si todos fallaron al derivar) y, si `discarded_candidates > 0`, `  (discarded <n> candidate(s) due to derivation errors)` (con singular `candidate` para `1` y plural `candidates` para `> 1`). Cierra con `Summary: <m>/<n> exact matches, total distance: <d>`.
  - En modo parsimonia: cabecera `<id> (mode: parsimony, alignment cost: <cost>)` seguida de `  <rank>. *<proto> (parsimony: <p>)`. Cierra con `Summary: <n> cognate set(s) reconstructed, total parsimony cost: <p>` (con singular `cognate set` para `1` y plural `cognate sets` en otro caso).

#### 2. `markdown`
Las celdas de tabla escapan `|` como `\|`.
- **`run`**: tabla GFM `| Input | Output |` seguida de `| --- | --- |` y una fila por palabra.
- **`trace` (reglas planas)**: por cada palabra:
  - Encabezado `## <input> -> <output>`
  - Si hay pasos: tabla `| Rule ID | Rule | Before | After |`; si no hay pasos: `_No changes._`.
- **`trace` (con `--stage`)**: por cada palabra:
  - Encabezado `## <input> -> <output> (stage: <target_stage>)`
  - Por cada etapa en la ruta: encabezado `### <stage_id> — <stage_name> (<stage_input> -> <stage_output>)`, seguido de la tabla `| Rule ID | Rule | Before | After |` o `_No changes._`.
- **`compare`**: tabla GFM `| Input | <stage_1> | <stage_2> | ... |` con una fila por palabra.
- **`align`** (Hito 6): por cada conjunto de cognados, encabezado `## <id> (cost: <cost>)` y tabla GFM `| Variety | 1 | 2 | ... |` con `-` para huecos.
- **`correspondences`** (Hito 6): tabla GFM `| <var_1> | <var_2> | ... | Count | Regular | Cognates |`.
- **`verify`** (Hito 6, mejorado en Hito 7): por cada hipótesis, encabezado `## <id> — *<proto> (from: <from_stage>)` y tabla GFM `| Stage | Predicted | Attested | Match | Distance |` (donde `Match` muestra `ok`, `stress mismatch` cuando `!exact_match && segmental_match`, o `mismatch`), cerrando con una sección `## Summary` y tabla de totales.
- **`reconstruct`** (Hito 7): por cada conjunto de cognados, encabezado `## <id> (mode: <mode>[, from: <from_stage>], alignment cost: <cost>)` y tabla GFM `| Rank | Proto | Distance | Matched | Parsimony | Refined |` en modo guiado (o `| Rank | Proto | Parsimony |` en modo parsimonia; si no hubo candidatos válidos, `_No valid candidates._`; y si `discarded_candidates > 0`, una nota `_Discarded <n> candidate(s) due to derivation errors._`), cerrando con `## Summary` y tabla de totales.

#### 3. `json`
JSON válido conforme a RFC 8259 generado a mano de forma determinista (indentación de 2 espacios, salto de línea final `\n` y escape completo de caracteres de control, comillas `\"` y barras `\\`). El orden de claves de cada objeto es fijo:
- **`run`**:
  ```json
  {
    "command": "run",
    "stage": null,
    "results": [
      {
        "input": "vitam",
        "output": "vida",
        "rules_fired": ["R1", "R3"]
      }
    ]
  }
  ```
  (`"stage"` toma `null` para reglas planas o el `"<stage_id>"` indicado cuando se usa `--stage`).
- **`trace` (reglas planas)**:
  ```json
  {
    "command": "trace",
    "stage": null,
    "results": [
      {
        "input": "vitam",
        "output": "vida",
        "steps": [
          {
            "rule_id": "R1",
            "rule_name": "Final -m deletion",
            "before": "vitam",
            "after": "vita"
          }
        ]
      }
    ]
  }
  ```
- **`trace` (con `--stage`)**:
  ```json
  {
    "command": "trace",
    "stage": "attic",
    "results": [
      {
        "input": "tʰeːs",
        "output": "tʰeːs",
        "stages": [
          {
            "stage_id": "pie",
            "stage_name": "Proto-Indo-European",
            "input": "tʰeːs",
            "output": "tʰeːs",
            "steps": []
          }
        ]
      }
    ]
  }
  ```
- **`compare`**:
  ```json
  {
    "command": "compare",
    "stages": ["attic", "ionic"],
    "results": [
      {
        "input": "maːtʰeːs",
        "outcomes": {
          "attic": "meːtʰeːs",
          "ionic": "meːtʰeːs"
        }
      }
    ]
  }
  ```
  (Las claves de `"outcomes"` respetan el mismo orden que el arreglo `"stages"`).
- **`align`** (Hito 6):
  ```json
  {
    "command": "align",
    "results": [
      {
        "id": "life",
        "varieties": ["french", "italian", "spanish"],
        "cost": 30,
        "columns": [
          { "french": "v", "italian": "v", "spanish": "v" },
          { "french": "ˈi", "italian": "ˈi", "spanish": "ˈi" },
          { "french": null, "italian": "t", "spanish": "d" },
          { "french": "ə", "italian": "a", "spanish": "a" }
        ]
      }
    ]
  }
  ```
- **`correspondences`** (Hito 6):
  ```json
  {
    "command": "correspondences",
    "varieties": ["french", "italian", "spanish"],
    "min_frequency": 2,
    "total_cognates": 3,
    "total_columns": 12,
    "entries": [
      {
        "reflexes": { "french": null, "italian": "t", "spanish": "d" },
        "count": 2,
        "is_identity": false,
        "is_regular": true,
        "occurrences": [
          {
            "cognate_id": "life",
            "column": 2,
            "position": "medial",
            "contexts": {
              "french": { "left": "i", "right": "ə" },
              "italian": { "left": "i", "right": "a" },
              "spanish": { "left": "i", "right": "a" }
            }
          }
        ]
      }
    ]
  }
  ```
- **`verify`** (Hito 6):
  ```json
  {
    "command": "verify",
    "from_stage": "classical_latin",
    "ignore_stress": false,
    "summary": {
      "total_hypotheses": 1,
      "matched_hypotheses": 1,
      "total_reflexes": 2,
      "matched_reflexes": 2,
      "total_distance": 0
    },
    "results": [
      {
        "id": "life",
        "proto": "vˈiːtam",
        "from_stage": "classical_latin",
        "all_matched": true,
        "matched_count": 2,
        "total_count": 2,
        "total_distance": 0,
        "comparisons": {
          "italian": {
            "predicted": "vˈita",
            "attested": "vˈita",
            "exact_match": true,
            "segmental_match": true,
            "distance": 0,
            "alignment": [
              { "predicted": "v", "attested": "v" }
            ]
          }
        }
      }
    ]
  }
  ```
- **`reconstruct`** (Hito 7):
  ```json
  {
    "command": "reconstruct",
    "mode": "guided",
    "from_stage": "classical_latin",
    "ignore_stress": false,
    "summary": {
      "total_sets": 1,
      "exact_matches": 1,
      "total_distance": 0
    },
    "results": [
      {
        "id": "life",
        "from_stage": "classical_latin",
        "alignment_cost": 30,
        "discarded_candidates": 0,
        "candidates": [
          {
            "rank": 1,
            "proto": "vˈiːta",
            "parsimony_cost": 19,
            "refined": false,
            "verification": {
              "all_matched": true,
              "matched_count": 3,
              "total_count": 3,
              "total_distance": 0,
              "comparisons": {
                "french": {
                  "predicted": "vˈiə",
                  "attested": "vˈiə",
                  "exact_match": true,
                  "segmental_match": true,
                  "distance": 0
                }
              }
            }
          }
        ]
      }
    ]
  }
  ```
  (En modo `"parsimony"`, `"from_stage"` y `"verification"` son `null`, y `"summary.exact_matches"` es `0` mientras `"summary.total_distance"` contiene la suma de `parsimony_cost` del mejor candidato de cada conjunto.)

### Errores (`CliError`) y códigos de salida
- **`0`**: ejecución exitosa (incluye el caso válido de 0 palabras de entrada, `verify` sin `--check` cuando el informe se genera correctamente y `ErrorKind::BrokenPipe` al escribir en `stdout`, que finaliza silenciosamente sin mensaje de error).
- **`2`**: error de sintaxis o conflicto de argumentos de línea de comandos (manejado por `clap`).
- **`1`**: error de ejecución (`CliError`), impreso en `stderr` con el prefijo `error: <mensaje>`, o bien `verify --check` cuando al menos una hipótesis presentó desajustes (en este último caso escribe el informe completo sin imprimir `error: ...` en `stderr`):
  - `Io { path: String, source: std::io::Error }`: fallo de lectura/escritura indicando la ruta del archivo o `"stdin"`/`"stdout"`.
  - `Dsl(DslError)`: error de léxico, sintaxis o validación en el archivo de reglas.
  - `EmptyInventory`: el archivo DSL no declara ninguna sentencia `segment`.
  - `Tokenize { word: String, source: TokenizeError }`: error al tokenizar una palabra sin `--spaced`.
  - `SpacedParse { word: String, source: InventoryError }`: símbolo desconocido al parsear con `--spaced`.
  - `Engine { word: String, source: EngineError }`: fallo durante la evaluación de reglas o derivación en árbol.
  - `MissingStage`: el archivo define bloques `stage` pero `run`/`trace` se invocó sin `--stage`.
  - `UnexpectedStage(String)`: se pasó `--stage` en `run`/`trace` sobre un archivo de reglas planas.
  - `CompareRequiresDialectTree`: `compare` se invocó sobre un archivo sin bloques `stage`.
  - `VerifyRequiresDialectTree` (Hito 6): `verify` se invocó sobre un archivo sin bloques `stage`.
  - `ReconstructGuidedOnlyOption(String)` (Hito 7): `--from-stage`, `--no-refine` o `--ignore-stress` en `reconstruct` se combinó con `--no-rules` o con un archivo sin bloques `stage`.
  - `DuplicateStageSelection(String)`: etapa repetida en `--stages`.
  - `UnknownStage(String)`: etapa solicitada en `--stage`, `--stages` o `--from-stage` inexistente en el árbol.
  - `StdinConflict`: `<RULES>` es `-` y la entrada de palabras/cognados/hipótesis también requiere `stdin`.
  - `Comparative(ComparativeError)` (Hitos 6–7): error de validación o evaluación en `src/comparative/`.
  - `InvalidTable { path: String, line: usize, message: String }` (Hito 6): cabecera o fila inválida en una tabla TSV de cognados o hipótesis.
  - `InvalidAlignInput(String)` (Hito 6): mezcla de formas etiquetadas (`VARIETY=WORD`) y sin etiquetar, variedad vacía o forma vacía / `-` en `align`.
  - `InsufficientAlignForms` (Hito 6): menos de 2 formas pasadas posicionalmente a `align`.
  - `InvalidReconstructInput(String)` (Hito 7): formas posicionales inválidas en `reconstruct` (mezcla de estilos, formas sin etiquetar en modo guiado, variedad o forma vacía / `-`) o `--top 0`.
  - `InsufficientReconstructForms` (Hito 7): menos de 2 formas pasadas posicionalmente a `reconstruct`.
  - `DuplicateVariety(String)` (Hitos 6–7): nombre de variedad repetido en las formas posicionales de `align` o `reconstruct`.
