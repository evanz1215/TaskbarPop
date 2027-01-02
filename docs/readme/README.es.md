# TaskbarPop

[English](../../README.md) · [繁體中文](README.zh-Hant.md) · [简体中文](README.zh-Hans.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · **Español** · [Português (Brasil)](README.pt-BR.md) · [Français](README.fr.md) · [Deutsch](README.de.md)

Ten a mano una docena de aplicaciones sin llenar la barra de tareas. TaskbarPop las reúne en unos pocos iconos de grupo: haz clic en uno y sus aplicaciones aparecerán encima, listas para abrirlas, cambiar a su ventana o arrastrar archivos sobre ellas.

<img src="../images/demo.gif" width="720" alt="Abrir un grupo, agregar un archivo desde el escritorio, reordenar iconos, abrir un archivo con una aplicación, cambiar a una ventana abierta y la cuadrícula">

*Por orden: abrir un grupo, arrastrar un archivo desde el escritorio, reordenar arrastrando, soltar un archivo sobre una aplicación para abrirlo, cambiar a una ventana ya abierta y la cuadrícula. El escritorio es una ilustración; los grupos los dibuja el propio TaskbarPop.*

<img src="../images/before-after.png" width="732" alt="Antes y después: doce iconos de aplicaciones en la barra de tareas, y las mismas aplicaciones en tres grupos">

*Arriba: 12 aplicaciones, 12 iconos. Abajo: las mismas 12 aplicaciones en tres grupos, con uno abierto.*

- **Menos desorden.** Un solo icono reúne hasta 12 aplicaciones, archivos, carpetas o sitios web.
- **Arrastrar y soltar.** Arrastra archivos desde el escritorio, arrastra los iconos para reordenarlos o suelta un archivo sobre una aplicación para abrirlo.
- **Fácil de configurar.** La primera vez busca aplicaciones comunes en tu PC y te propone grupos.
- **Vuelve a tus ventanas.** Las aplicaciones ya abiertas tienen un pequeño punto debajo. Haz clic en una para volver a su ventana.
- **A tu gusto.** Dos disposiciones, tres estilos, tres animaciones y tema claro u oscuro.
- **9 idiomas.** Usa el idioma de Windows, o el que tú elijas.

<img src="../images/styles.png" width="732" alt="Los tres estilos: Círculos, Fondo compartido y Solo iconos">

*Estilos, de izquierda a derecha: Círculos, Fondo compartido, Solo iconos.*

## Instalación

Necesitas Windows 11 o Windows 10 (22H2) de 64 bits con la barra de tareas en la parte inferior de la pantalla. No hacen falta permisos de administrador ni instalar nada más.

1. Descarga `TaskbarPop-Setup-x.y.z.exe` de la [última versión](../../../../releases/latest) y ejecútalo.
2. El instalador no está firmado, así que Windows puede mostrar “Windows protegió su PC”. Si confías en el origen del archivo, elige “Más información” y luego “Ejecutar de todas formas”.
3. La última página tiene dos opciones: “Crear un acceso directo en el escritorio” y “Ejecutar TaskbarPop”. Desmarca las que no quieras.

La primera vez que se abre, TaskbarPop te guía en tres pasos:

1. **Elige aplicaciones para tus grupos.** Cada categoría que marques se convierte en un grupo. Podrás cambiarlo todo después.
2. **Pon tus grupos en la barra de tareas.** Elige “Poner en la barra de tareas” en cada grupo y responde “Sí” si Windows pregunta.
3. **Iniciar con Windows.** Actívalo para que el primer clic tras encender el PC sea rápido.

Puedes saltarte los dos últimos y hacerlos más tarde en la ventana de configuración.

TaskbarPop sigue funcionando en segundo plano y muestra un icono azul con tres puntos blancos en el extremo derecho de la barra de tareas. Windows puede ocultarlo dentro de “^”. Arrástralo fuera si quieres verlo siempre.

## Actualizaciones

TaskbarPop se conecta a GitHub una vez al día para buscar una versión nueva. La descarga y la instala cuando llevas 5 minutos sin usar el PC y no hay ninguna aplicación a pantalla completa. Tus grupos, tu configuración y los iconos anclados se conservan. En una conexión de uso medido, no busca ni descarga nada por su cuenta.

- **Para desactivarlo:** abre la ventana de configuración, elige “Acerca de” y desactiva “Actualizar automáticamente”. A partir de entonces, TaskbarPop no busca actualizaciones por su cuenta. Para saber a qué se conecta, consulta [Privacidad y conexiones](#privacidad-y-conexiones).
- **Para actualizar ahora mismo:** elige “Buscar actualizaciones” en la misma página y luego “Actualizar ahora”. También funciona con las actualizaciones automáticas desactivadas.
- **Para actualizar a mano:** descarga el instalador de la [última versión](../../../../releases/latest) y ejecútalo. Hazlo una vez si tienes la versión 1.0.0, que no se actualiza sola. También sirve para reparar TaskbarPop si se fue la luz durante una actualización.

## Poner un grupo en la barra de tareas

Abre TaskbarPop desde el menú Inicio, selecciona un grupo y marca “Mostrar en la barra de tareas”. Responde “Sí” si Windows pregunta. Hazlo una vez con cada grupo.

- **Windows no pregunta:** Windows 10 nunca lo hace. En Windows 11, comprueba que las notificaciones de Windows estén activadas. Si antes elegiste “No”, quizá tengas que reiniciar el PC.
- **Para quitar un grupo de la barra de tareas:** haz clic con el botón derecho en su icono y elige “Desanclar de la barra de tareas”. En Windows 10 también puedes desmarcar la casilla. Windows 11 no permite que los programas desanclen iconos, así que allí desmarcarla no tiene efecto.
- **Accesos directos del menú Inicio:** los grupos anclados también aparecen en la carpeta `TaskbarPop` del menú Inicio. Windows necesita esos accesos directos, así que no los borres.
- **No aparece la casilla “Mostrar en la barra de tareas”:** tu versión de Windows no la admite. Abre `%USERPROFILE%\.taskbarpop\shortcuts`, haz Mayús + clic derecho en el acceso directo del grupo y elige “Anclar a la barra de tareas”.

## Uso

| Para | Haz esto |
|---|---|
| Abrir o cerrar un grupo | Haz clic en su icono. También se cierra con Esc o al hacer clic en otro lugar. |
| Abrir un grupo con el teclado | Pulsa el atajo de teclado del grupo, por ejemplo Ctrl+Alt+1. La primera aplicación queda seleccionada, así que puedes usar enseguida las flechas izquierda y derecha y Entrar. Pulsa de nuevo el atajo para cerrar el grupo. El atajo se asigna en la página “Grupos” de la configuración. |
| Abrir una aplicación | Haz clic en ella, o selecciónala con las flechas izquierda y derecha y pulsa Entrar. En la cuadrícula, las flechas arriba y abajo cambian de fila. Si ya está abierta, se muestra su ventana. |
| Abrir una aplicación con una tecla | En un grupo abierto, pulsa del 1 al 9 para las nueve primeras aplicaciones, o el 0 para la décima. También sirve el teclado numérico. Con la tecla Mayús pulsada, la aplicación se inicia de nuevo aunque ya esté abierta. |
| Abrir todo un grupo a la vez | Pulsa Ctrl+Entrar en el grupo abierto, o haz clic con el botón derecho en una aplicación y elige “Abrir todo”. Se omiten las aplicaciones que ya tienen una ventana abierta. Los archivos, las carpetas y los sitios web se abren siempre. |
| Iniciar de nuevo una aplicación abierta | Haz clic en ella con el botón derecho y elige “Abrir ventana nueva”. También puedes hacer clic en ella con la tecla Mayús pulsada o con el botón central. |
| Elegir una ventana de una aplicación | Haz clic en ella con el botón derecho y elige la ventana al principio del menú. Las ventanas aparecen cuando la aplicación tiene dos o más, hasta 9, empezando por la última que usaste. |
| Ejecutar una aplicación como administrador | Haz clic en ella con el botón derecho y elige “Ejecutar como administrador”. Para hacerlo siempre, elige “Ejecutar siempre como administrador” o haz clic en el escudo junto a la aplicación en la configuración. Es posible que Windows te pida confirmación. Solo aparece en las aplicaciones compatibles. |
| Agregar algo a un grupo | Abre el grupo y arrastra archivos, carpetas o accesos directos desde el escritorio o el Explorador de archivos a un hueco del grupo. Tus archivos se quedan donde están. |
| Abrir un archivo con una aplicación | Abre el grupo y arrastra el archivo desde el escritorio o el Explorador de archivos sobre la aplicación. Los accesos directos, programas y carpetas se agregan al grupo. |
| Reordenar las aplicaciones | Arrastra un icono a su nuevo lugar en el grupo abierto. |
| Mover una aplicación a otro grupo | Arrastra su icono sobre el icono del otro grupo en la barra de tareas. Ese grupo tiene que estar anclado y visible. |
| Cambiar la disposición | Abre la configuración, elige “Apariencia” y, en “Disposición”, elige “Arco” o “Cuadrícula”. Se aplica a todos los grupos. |
| Cambiar el estilo | Haz clic con el botón derecho en una aplicación de un grupo abierto y elige “Círculos”, “Fondo compartido” o “Solo iconos”. |
| Abrir la configuración | Haz clic en el icono de TaskbarPop en el extremo derecho de la barra de tareas, o abre TaskbarPop desde el menú Inicio. |
| Salir | Haz clic con el botón derecho en el icono de TaskbarPop en el extremo derecho de la barra de tareas y elige “Salir”. Al hacer clic en cualquier grupo se inicia de nuevo. |

Mientras arrastras, un texto junto al puntero indica qué pasará al soltar. Hasta entonces no cambia nada. Para cancelar, pulsa Esc o suelta en cualquier otro lugar.

Un pequeño punto debajo de una aplicación indica que tiene una ventana abierta. Si tiene varias, vuelves a la última que usaste, y al hacer clic de nuevo pasas por las demás una tras otra. Con dos ventanas hay dos puntos, y con tres o más, tres. Una aplicación que solo tiene un icono en el extremo derecho de la barra de tareas, sin ninguna ventana, no tiene punto. Al hacer clic en ella, se inicia como siempre.

Los atajos de teclado solo funcionan mientras TaskbarPop está en ejecución, así que conviene activar “Iniciar con Windows”. Un grupo que no está en la barra de tareas se abre en el centro de la parte inferior de la pantalla donde está el puntero del ratón. En los teclados con tecla AltGr, AltGr equivale a Ctrl+Alt, por lo que un atajo como Ctrl+Alt+Q puede impedirte escribir el carácter que se obtiene con AltGr+Q.

## Configuración

<img src="../images/settings.png" width="700" alt="La página “Grupos” de la ventana de configuración">

Los cambios se guardan solos y se aplican la próxima vez que abras un grupo.

- **Grupos:** crea, renombra y elimina grupos. Agrega, quita y reordena aplicaciones. También puedes arrastrar archivos y accesos directos a un grupo. Haz clic en el icono de un grupo o de una aplicación para usar tu propia imagen: PNG, JPG, BMP, ICO o el icono de un programa o acceso directo. Elige “Agregar sitio web…” para agregar un sitio web: el nombre y el icono son opcionales, y si no eliges un icono, TaskbarPop intenta usar el del sitio. Los elementos que no se encuentran aparecen marcados, y con “Ubicar…” puedes indicar su nueva ubicación. Para asignar un atajo de teclado a un grupo, haz clic en el botón pequeño “Atajo de teclado”, debajo del nombre del grupo. En el cuadro que se abre, haz clic en el campo y pulsa las teclas que quieras, por ejemplo Ctrl+Alt+1. El atajo se guarda al momento; pulsa Esc para cancelar. Después, el botón muestra el atajo. Para desactivarlo sin perderlo, haz clic en el botón y desmarca “Activar el atajo de teclado”. Las letras y los números necesitan dos de las teclas Ctrl, Alt y Shift, y de F1 a F12 hace falta Ctrl o Alt. No se pueden usar Alt+F4 ni la tecla Windows.
- **Apariencia:** elige la disposición, el estilo, la animación y el tema, con vista previa.
- **General:** elige el idioma, si TaskbarPop se inicia con Windows y si al hacer clic en una aplicación abierta se cambia a su ventana. Cuatro opciones cambian el comportamiento de un grupo abierto: “Cerrar al alejar el puntero” (desactivada al principio), “Mostrar los nombres de las aplicaciones”, “Mostrar puntos en las aplicaciones abiertas” y “Mostrar la sugerencia de ventana nueva”.
- **Copia de seguridad y traslado:** al final de la página “General”, elige “Exportar…” para guardar los grupos, la configuración y los iconos personalizados en un archivo. En otro PC, o para volver a un estado anterior, elige “Importar…”. Primero se muestra el contenido del archivo; al importarlo, se reemplazan todos los grupos y la configuración actuales, sin combinarlos. Antes se guarda una copia de seguridad, y durante 30 segundos puedes elegir “Deshacer”. Las actualizaciones automáticas no se incluyen en el archivo, así que cada PC conserva su propio ajuste. “Ejecutar siempre como administrador” solo se conserva si lo marcas al importar. Los grupos que tienen otro nombre o que no están en el archivo se tienen que volver a anclar a la barra de tareas.
- **Acerca de:** consulta la versión, busca actualizaciones y elige si TaskbarPop se actualiza automáticamente. En “Informes de problemas” puedes abrir el archivo de registro, copiar la información de diagnóstico e informar de un problema. También puedes abrir la página del proyecto en GitHub y la licencia.

Si cambias el nombre de un grupo ya anclado, desánclalo y vuelve a anclarlo para que el nombre se actualice en la barra de tareas.

## Editar los archivos de configuración

También puedes editar los grupos como texto en `%USERPROFILE%\.taskbarpop\groups.json`:

```json
{
  "groups": [
    {
      "id": "dev",
      "name": "Desarrollo",
      "items": [
        { "name": "VS Code", "appId": "Microsoft.VisualStudioCode" },
        { "name": "Mis proyectos", "path": "%USERPROFILE%\\repos" },
        { "name": "GitHub", "path": "https://github.com" }
      ]
    }
  ]
}
```

- `id`: letras minúsculas sin acentos, números y guiones, hasta 32 caracteres. No lo cambies después de anclar el grupo.
- `name`: el nombre que ves. También es el nombre del acceso directo.
- `items`: hasta 12. Cada uno lleva un `appId` o un `path`. El `path` puede ser un programa, un archivo, una carpeta, un acceso directo o una dirección web. Escribe cada barra invertida como `\\`.
- `admin`: opcional, en cada aplicación. Con `true`, esa aplicación se ejecuta siempre como administrador.
- `icon`: aparece en un grupo o una aplicación cuando eliges tu propia imagen en la configuración. Es el nombre de un archivo de `%USERPROFILE%\.taskbarpop\custom-icons`. Bórralo para volver al icono original.
- `hotkey`: opcional, en un grupo. Es el atajo de teclado que abre el grupo, por ejemplo `"Ctrl+Alt+1"`. Sigue las mismas reglas que en la configuración; si no las cumple, se ignora. Si dos grupos tienen el mismo atajo, solo funciona en el primero.
- `hotkeyOff`: opcional, en un grupo. `true` desactiva el atajo del grupo, pero lo conserva en el archivo. Así, otro grupo puede usar el mismo atajo.

Para encontrar un `appId`, cambia `code` por parte del nombre de la aplicación:

```powershell
Get-StartApps code
```

Los cambios en las aplicaciones se ven la próxima vez que abras el grupo. Después de crear, eliminar o renombrar un grupo, ejecuta esto para actualizar los accesos directos y luego ancla los grupos nuevos:

```powershell
& "$env:USERPROFILE\.taskbarpop\app\TaskbarPop.exe" --install
```

Un atajo de teclado que agregues o cambies aquí funciona después de abrir cualquier grupo o de reiniciar TaskbarPop.

Tanto la ventana de configuración como arrastrar en un grupo abierto cambian `groups.json`, y TaskbarPop guarda copias en `%USERPROFILE%\.taskbarpop\backups`. La ventana de configuración guarda una copia antes de su primer cambio. Al arrastrar, se guarda antes del primer cambio del día, y otra vez si el archivo se modificó en otro lugar entretanto. Se conservan las 10 copias más recientes, además del archivo original. Cuando TaskbarPop cambia el archivo, se pierden los comentarios y el formato.

La disposición, el estilo, la animación, el tema, el idioma, lo que ocurre al hacer clic en una aplicación abierta, las cuatro opciones de los grupos abiertos y las actualizaciones automáticas están en `settings.json`, en la misma carpeta:

| Opción | Valores |
|---|---|
| `layout` | `arc`, `grid` |
| `style` | `circle`, `fan`, `bare` |
| `feel` | `smooth`, `soft`, `bouncy` |
| `theme` | `system`, `light`, `dark` |
| `language` | `system`, `en`, `zh-Hant`, `zh-Hans`, `ja`, `ko`, `es`, `pt-BR`, `fr`, `de` |
| `whenRunning` | `switch`, `launch` |
| `collapseOnLeave` | `on`, `off` |
| `showNames` | `on`, `off` |
| `showDots` | `on`, `off` |
| `showHint` | `on`, `off` |
| `autoUpdate` | `on`, `off` |

## Tamaño y recursos

| Elemento | Medición (versión 2.6.0) |
|---|---|
| Memoria en segundo plano | 10,6 MB en la columna “Memoria” del Administrador de tareas (14,0 MB de bytes privados), medido con la versión 2.5.0 |
| CPU en reposo | 0 % (0 ms de tiempo de procesador en 60 segundos) |
| Instalador | 7,3 MB |
| Instalado | 28,5 MB, incluido el desinstalador |

Medido con la versión 2.6.0, salvo la memoria, que se midió con la versión 2.5.0 tras 6 minutos en segundo plano. El PC tenía Windows 11 26H2 (compilación 26300.10251), un Intel Core i9-10900KF y 32 GB de memoria (64 GB cuando se midió el uso de memoria). En tu PC los valores pueden ser distintos. La ventana de configuración es un programa aparte que solo se ejecuta mientras está abierta, así que no se incluye. Para medirlo en tu PC, ejecuta `pwsh scripts\measure.ps1` desde el código fuente.

## Comparación con otras herramientas

Según la página oficial de cada herramienta y, en el caso de Taskbar Groups, también las notas de versión, consultadas el 30 de diciembre de 2026: [Taskbar Groups](https://github.com/tjackenpacken/taskbar-groups), [Stacky](https://github.com/pawelt/stacky) y [Start11](https://www.stardock.com/products/start11/). “No se menciona” significa que esas fuentes no lo dicen, no que la función no exista.

| Característica | TaskbarPop | Taskbar Groups | Stacky | Start11 |
|---|---|---|---|---|
| Precio y licencia | Gratis, MIT | Gratis, MIT | Gratis, Apache-2.0 | De pago, comercial |
| Estado de las versiones | [Última versión](../../../../releases/latest) | La última es v0.2.0.0, una versión preliminar | Ya no se mantiene | La última es v3 |
| Versiones de Windows | 11 y 10 (22H2), 64 bits | No se menciona | No se menciona | 11 y 10 |
| Cómo funciona | Iconos de grupo en la barra de tareas de Windows que se abren en arco o cuadrícula | Un acceso directo anclado a la barra de tareas abre un grupo | Una carpeta de accesos directos se convierte en un menú de la barra de tareas | Sustituye el menú Inicio y personaliza la barra de tareas; Alt + arrastrar agrupa aplicaciones de la barra de tareas |
| Qué admite un grupo | Hasta 12 aplicaciones, archivos, carpetas, accesos directos y sitios web | Aplicaciones, carpetas, accesos directos .lnk y juegos de Steam | Accesos directos | Aplicaciones de la barra de tareas; un grupo anclado puede iniciar varias aplicaciones con un clic |
| Atajo de teclado para abrir un grupo | Sí | No se menciona | No se menciona | No se menciona |
| Teclas en un grupo abierto | Flechas y Entrar; 1–0 abren elementos, Ctrl+Entrar abre todos los que aún no están abiertos | 1–0 abren elementos, Ctrl+Entrar abre todos | No se menciona | No se menciona |
| Cambiar a una ventana ya abierta | Sí | No se menciona | No se menciona | No se menciona |
| Iconos personalizados | PNG, JPG, BMP, ICO o el icono de un programa o acceso directo | PNG, JPG, ICO, EXE, LNK | No se menciona | No se menciona |
| Actualizaciones automáticas | Sí, se pueden desactivar | No se menciona | No se menciona | No se menciona |
| Idiomas de la interfaz | 9 | No se menciona | No se menciona | 9 |
| Posición de la barra de tareas | Solo en la parte inferior de la pantalla | También vertical y superior | No se menciona | También vertical |
| Instalador con firma digital | Todavía no | No se menciona | No se menciona | No se menciona |

## Privacidad y conexiones

TaskbarPop no recopila ningún dato: no hay cuentas, estadísticas de uso ni anuncios. Solo se conecta a Internet en dos casos:

- **Actualizaciones:** se conecta a GitHub una vez al día para buscar una versión nueva, y también cuando eliges “Buscar actualizaciones”. Para que no lo haga cada día, abre la ventana de configuración, elige “Acerca de” y desactiva “Actualizar automáticamente”.
- **Iconos de sitios web:** cuando agregas un sitio web con “Agregar sitio web…” y no eliges un icono, le pide una vez su icono (`/favicon.ico`) a ese sitio. Si el sitio redirige, sigue la redirección hasta donde apunta, 3 veces como máximo. No envía cookies ni lee la página. Si eliges tu propio icono, no se conecta.

Tus grupos, tu configuración y tus iconos solo se guardan en tu PC, en `%USERPROFILE%\.taskbarpop`. “Copiar información de diagnóstico” solo copia texto al Portapapeles; no se envía a ningún sitio a menos que lo pegues tú.

## Desinstalación

1. Haz clic con el botón derecho en cada grupo de la barra de tareas y elige “Desanclar de la barra de tareas”.
2. En Windows, abre Configuración → Aplicaciones → Aplicaciones instaladas (“Aplicaciones y características” en Windows 10), busca TaskbarPop y elige “Desinstalar”.

Tus grupos y tu configuración se quedan en `%USERPROFILE%\.taskbarpop` por si vuelves a instalarlo. Borra esa carpeta si no los quieres.

## Desarrollo

Consulta la [guía de desarrollo (en inglés)](../development.md) para compilar, probar o traducir TaskbarPop.

## Licencia

TaskbarPop se distribuye bajo la [licencia MIT](../../LICENSE).
