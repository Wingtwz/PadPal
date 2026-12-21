# PadPal

[English](README.md) · **Español**

Controla el escritorio de Windows con un mando. Puedes mover el puntero, hacer clic, desplazarte por una página y abrir el teclado en pantalla sin tener que recurrir al ratón ni al teclado físico.

![Capa Escritorio de PadPal con los controles predeterminados del mando y el botón A asignado a Intro](docs/screenshots/desktop-es.png)

## Primeros pasos

1. Descarga el instalador para Windows x64 (`PadPal-<versión>-x64.exe`) desde [Releases](https://github.com/Wingtwz/PadPal/releases).
2. Ejecuta el instalador y acepta la solicitud de permisos de administrador de Windows.
3. Conecta el mando y abre **PadPal** desde el menú Inicio. Mueve el stick izquierdo para probarlo.

Para usar el mando en la pantalla de inicio de sesión, activa **General → Iniciar con Windows**.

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

## Personaliza los controles

Abre **Escritorio** o **Shift**, selecciona un control en el dibujo del mando y elige una acción. Pulsa **Guardar y aplicar** o **Ctrl + S**.

Para activar o desactivar temporalmente una capa, haz clic derecho en el icono de PadPal de la bandeja del sistema y selecciona **Capa Escritorio** o **Capa Shift**. El perfil guardado se mantiene intacto.

En **General → Avanzado → Importar perfil**, elige un JSON de hasta 256 KiB. Un perfil completo sustituye el borrador. Si el archivo es parcial, se incorporan los ajustes válidos y se mantienen los valores actuales de los demás. Puedes deshacer la importación antes de guardar.

Si aparece **Reparar perfil**, úsalo solo si confías en el archivo guardado. PadPal recupera los ajustes válidos, completa el resto con valores predeterminados y sustituye el archivo sin guardar una copia. Si el JSON no se puede interpretar, se usa el perfil predeterminado.

[Historial de cambios (en inglés)](CHANGELOG.md)
