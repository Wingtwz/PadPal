# PadPal

[English](README.md) · **Español**

Controla el escritorio de Windows con tu mando. Mueve el puntero, haz clic, desplázate por una página y abre el teclado en pantalla. Con la capa **Shift**, tus atajos siguen disponibles incluso mientras juegas. Por ejemplo, mantén pulsado **Guide** y pulsa **A** para pausar o reanudar la música.

![Capa Escritorio con los controles predeterminados del mando y el botón A configurado para mantener pulsada la tecla Intro](docs/screenshots/desktop-es.png)

## Primeros pasos

1. Descarga el instalador para Windows x64 (`PadPal-<versión>-x64.exe`) desde [Releases](https://github.com/Wingtwz/PadPal/releases).
2. Ejecuta el instalador y acepta la solicitud de permisos de administrador de Windows.
3. Conecta el mando y abre **PadPal** desde el menú Inicio. Mueve el stick izquierdo para probarlo.

Para usar el mando en la pantalla de inicio de sesión, activa **General → Iniciar con Windows**.

![Ajustes de General para el inicio, la pantalla completa, las actualizaciones, la apariencia y el idioma](docs/screenshots/general-es.png)

## Controles predeterminados

| Mando | Acción |
| --- | --- |
| Stick izquierdo | Mover el puntero |
| Pulsar el stick izquierdo | Abrir el teclado en pantalla |
| Stick derecho | Desplazarse por la página |
| RT / LT | Clic izquierdo / derecho |
| Cruceta | Teclas de dirección |
| A / B | Intro / Escape |
| Mantener pulsado Guide y pulsar A | Reproducir o pausar contenido multimedia |

Mantén pulsados **Back + Start** durante 0,7 segundos para pausar o reanudar la capa **Escritorio**. Los atajos de **Shift** siguen funcionando mientras Escritorio está en pausa. De forma predeterminada, PadPal también pausa Escritorio al detectar una aplicación a pantalla completa.

![Capa Shift con Guía como modificador y el botón A asignado a Reproducir / Pausar](docs/screenshots/shift-es.png)

## Personaliza los controles

Para configurar el modificador de **Shift**, abre el diálogo del modificador, pulsa un botón libre del mando y selecciona **Aceptar**. Mantén pulsado ese botón para usar la capa.

Abre **Escritorio** o **Shift**, selecciona un control en el dibujo del mando o en **Controles adicionales** y elige una acción. Pulsa **Guardar y aplicar** o **Ctrl + S**.

PadPal muestra el dibujo correspondiente cuando reconoce un mando Xbox 360, Xbox One, Xbox Series X|S, Nintendo Switch Pro, DualShock 4 o DualSense. Las asignaciones siguen la posición de los botones. Por ejemplo, la acción del botón inferior aparece en A en Xbox 360, Xbox One y Xbox Series X|S, en B en Switch Pro y en × en DualShock 4 y DualSense. Los demás mandos y las conexiones que ocultan el modelo usan un dibujo genérico que se adapta al tema elegido.

Los botones L4, R4, L5 y R5 que PadPal detecte aparecen en **Controles adicionales**, debajo del dibujo. Su ubicación física varía según el mando. En **Mando**, pulsa un botón para ver qué etiqueta se ilumina.

En **Escritorio** y **Shift**, los botones adicionales con asignación tienen el fondo resaltado y muestran debajo la acción de esa capa. Si el texto aparece cortado, pasa el ratón sobre el botón para leer la acción completa.

En **Mando**, junto al nombre aparece la API de entrada cuando se puede identificar. `DirectInput?` indica una coincidencia probable según la ruta del dispositivo y el identificador de SDL.

Para activar o desactivar temporalmente una capa, haz clic derecho en el icono de PadPal de la bandeja del sistema y selecciona **Capa Escritorio** o **Capa Shift**. El perfil guardado se mantiene intacto.

En **General → Avanzado → Importar perfil**, elige un JSON de hasta 256 KiB. Un perfil completo sustituye el borrador. Si el archivo es parcial, se incorporan los ajustes válidos y se mantienen los valores actuales de los demás. Puedes deshacer la importación antes de guardar.

Si aparece **Reparar perfil**, úsalo solo si confías en el archivo guardado. PadPal recupera los ajustes válidos, completa el resto con valores predeterminados y sustituye el archivo sin guardar una copia. Si el JSON no se puede interpretar, se usa el perfil predeterminado.

[Historial de cambios (en inglés)](CHANGELOG.md)
