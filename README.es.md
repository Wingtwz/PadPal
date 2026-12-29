# PadPal

[English](README.md) · **Español**

Controla el escritorio de Windows con tu mando. Mueve el puntero, haz clic, desplázate por una página y abre el teclado en pantalla. Con la capa **Shift**, tus atajos siguen disponibles incluso mientras juegas. Por ejemplo, mantén pulsado **Guía** y pulsa **A** para pausar o reanudar la música.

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
| Mantener pulsado Guía y pulsar A | Reproducir o pausar contenido multimedia |

Mantén pulsados **Select + Start** (**Vista + Menú** en Xbox One y Series) durante 0,7 segundos para pausar o reanudar la capa **Escritorio**. Los atajos de **Shift** siguen funcionando mientras Escritorio está en pausa. De forma predeterminada, PadPal también pausa Escritorio al detectar una aplicación a pantalla completa.

![Capa Shift con Guía como modificador y el botón A asignado a Reproducir / Pausar](docs/screenshots/shift-es.png)

## Personaliza los controles

Para configurar el modificador de **Shift**, abre el diálogo del modificador, pulsa un botón libre del mando y selecciona **Aceptar**. Mantén pulsado ese botón para usar la capa.

Abre **Escritorio** o **Shift**, selecciona un control en el dibujo del mando o en **Controles adicionales** y elige una acción. Pulsa **Guardar y aplicar** o **Ctrl + S**.

PadPal muestra el dibujo correspondiente para los mandos compatibles de Xbox, Nintendo Switch Pro, DualShock 4 y DualSense. Para los demás usa un dibujo genérico. Las asignaciones siguen la posición de los botones. Por ejemplo, el botón inferior es **A** en Xbox, **B** en Switch Pro y **×** en los mandos de PlayStation.

Para identificar un botón adicional, abre **Mando** y púlsalo para ver qué etiqueta se ilumina. En **Escritorio** y **Shift**, consulta **Controles adicionales** para ver la acción de cada botón. Pasa el ratón sobre el botón para leer la acción completa.

Para activar o desactivar temporalmente una capa, haz clic derecho en el icono de PadPal de la bandeja del sistema y selecciona **Capa Escritorio** o **Capa Shift**. Si prefieres controlar Escritorio desde la bandeja, selecciona **Quitar atajo** en **Combinación de Escritorio**.

### Personalizar los controles de un mando

PadPal utiliza el primer mando activo hasta que se desconecta. Entonces selecciona el siguiente disponible. Guarda los cambios antes de cambiar de mando. Al cambiar de configuración se descartan los cambios sin guardar.

1. Comprueba que el mando que quieres personalizar esté activo y abre **Escritorio** o **Shift**.
2. Activa **Configuración personalizada**. La primera vez, PadPal copia la configuración predeterminada guardada de ambas capas. Si un atajo usa un botón que tu mando no tiene, elige otro atajo o quítalo.
3. Ajusta los controles y pulsa **Guardar y aplicar**. Por ejemplo, puedes usar Captura como modificador de Shift en un mando y Guía en otro.

Desactiva **Configuración personalizada** para usar o editar los ajustes predeterminados que comparten los mandos. Vuelve a activarla para recuperar tus controles. También puedes editar los ajustes predeterminados sin ningún mando conectado. Las opciones de pausa por pantalla completa y por aplicación se aplican a todos los mandos.

Si PadPal reconoce dos mandos como el mismo dispositivo, ambos comparten la configuración personalizada. Si alternas entre la conexión por cable y la inalámbrica, puede que tengas que configurar el mismo mando dos veces.

### Importar y reparar

En **General → Avanzado → Importar perfil**, elige un archivo JSON de hasta 256 KiB. Un perfil completo sustituye la configuración predeterminada y los ajustes globales. Un perfil parcial solo actualiza los ajustes válidos que contiene.

La importación sustituye toda la configuración personalizada de cada mando incluido en el archivo. Los demás mandos conservan sus ajustes. Puedes deshacer la importación antes de guardar.

Usa **Reparar perfil** solo si confías en el archivo guardado. PadPal sustituye el archivo sin guardar una copia de seguridad. Conserva los ajustes válidos y restablece los demás a sus valores predeterminados. Si PadPal no puede leer el archivo, restaura todo el perfil predeterminado.

[Historial de cambios (en inglés)](CHANGELOG.md)
