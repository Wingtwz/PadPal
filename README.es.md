<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo-dark.png">
    <img src="docs/logo.png" width="84" alt="">
  </picture>
  <br>
  PadPal
</h1>

<p align="center">
  <strong>Controla tu PC con el mismo mando con el que juegas.</strong>
</p>

<p align="center">
  <a href="https://github.com/Wingtwz/PadPal/releases/latest"><img alt="Última versión" src="https://img.shields.io/github/v/release/Wingtwz/PadPal?label=versi%C3%B3n&amp;color=497454"></a>
  <img alt="Windows x64" src="https://img.shields.io/badge/Windows-x64-0078D4">
  <img alt="Idiomas EN / ES" src="https://img.shields.io/badge/idiomas-EN_%2F_ES-397A80">
  <a href="LICENSE"><img alt="Licencia GPL 3.0" src="https://img.shields.io/badge/licencia-GPL_3.0-65558F"></a>
</p>

<p align="center"><a href="README.md">English</a> · <strong>Español</strong></p>

¿Juegas en el PC desde el sofá? Con PadPal puedes iniciar sesión en Windows, cerrar una ventana, buscar un vídeo o abrir otro juego sin dejar el mando para ir a por el ratón.

[Descargar PadPal para Windows x64](https://github.com/Wingtwz/PadPal/releases/latest) · [Historial de cambios en inglés](CHANGELOG.md)

![Escritorio con un mando genérico y los controles adicionales L4 y R4 sin asignar](docs/screenshots/desktop-es.png)

## Del escritorio al juego

En el escritorio, mueve el puntero con el stick izquierdo y pulsa el gatillo derecho para hacer clic. Si necesitas escribir, pulsa el stick izquierdo para abrir el teclado en pantalla.

Por defecto, al detectar una aplicación a pantalla completa, PadPal pausa los controles de **Escritorio** para que puedas jugar sin mover el puntero ni enviar pulsaciones de teclado por accidente. Al volver al escritorio, los recuperas automáticamente.

En el escritorio, el botón inferior del mando equivale a **Intro**. Para pausar o reanudar la música, mantén pulsado **Guía** y pulsa **A** en Xbox, o mantén pulsado **PS** y pulsa **×** en DualSense. Así funciona **Shift**, una segunda capa de atajos que puedes seguir usando mientras juegas, incluso con Escritorio en pausa.

![Shift en un DualSense con el botón PS y el atajo PS + × para reproducir o pausar](docs/screenshots/shift-es.png)

## Mandos compatibles

PadPal funciona con mandos de Xbox, PlayStation, Nintendo Switch y otros fabricantes, tanto por cable como de forma inalámbrica.

![Mandos de Xbox Series, DualShock 4, DualSense, Nintendo Switch Pro y diseño genérico de PadPal](docs/gamepads.png)

Cuando PadPal reconoce el modelo, muestra su diseño y los nombres de sus botones. Para los demás mandos usa un diseño genérico.

Si tu mando tiene botones extra, como palancas traseras, puedes asignarles acciones en **Controles adicionales** siempre que PadPal los detecte por separado.

<details>
<summary>¿Y si PadPal todavía no reconoce mi mando?</summary>

PadPal utiliza SDL3 para reconocer los mandos. Si una versión más reciente de esta biblioteca añade compatibilidad con tu mando, puedes seleccionarla en **General → Avanzado → SDL3** sin esperar a que se actualice PadPal.

Elige un archivo `SDL3.dll` para Windows x64 de una fuente de confianza. Para volver a la versión que viene con PadPal, selecciona **Usar SDL incluida**.

</details>

## Primeros pasos

1. Descarga el archivo `PadPal-<versión>-x64.exe` de la [última versión](https://github.com/Wingtwz/PadPal/releases/latest).
2. Ejecuta el instalador y acepta la solicitud de permisos de administrador de Windows.
3. Conecta el mando, abre **PadPal** desde el menú Inicio y mueve el stick izquierdo. El puntero debería seguir el movimiento del stick.

**Desde que enciendes el PC.** Activa **General → Iniciar con Windows** para usar el mando en la pantalla de bloqueo, iniciar sesión y responder a los avisos del Control de cuentas de usuario (UAC).

## Controles predeterminados

La tabla usa los nombres de un mando de Xbox. Si usas otro mando, fíjate en la posición de los botones. El botón inferior, por ejemplo, es **A** en Xbox, **B** en Switch Pro y **×** en PlayStation.

| Acción | Control |
| --- | --- |
| Mover el puntero | Stick izquierdo |
| Clic izquierdo | Gatillo derecho (RT) |
| Clic derecho | Gatillo izquierdo (LT) |
| Desplazarte por una página | Stick derecho |
| Retroceder o avanzar en el navegador | LB (atrás) o RB (adelante) |
| Abrir el teclado en pantalla | Pulsa el stick izquierdo |
| Moverte por los menús | Cruceta |
| Pulsar Intro o Escape | A (Intro) o B (Escape) |
| Pausar o reanudar la música | Guía + A |

**¿Juegas en modo ventana?** Para pausar o reanudar **Escritorio**, mantén pulsado el atajo del mando. Puedes ajustar el tiempo de pulsación en **Atajo**.

## Adapta el mando a tu gusto

Imagina que quieres subir y bajar el volumen con la cruceta y seguir usándola para moverte por los menús. Puedes añadir esos dos atajos en **Shift** y conservar los controles de **Escritorio**.

1. Abre **Shift** y selecciona la dirección hacia arriba de la cruceta en el dibujo del mando.
2. En **Acción**, elige **Teclado**. Activa **Teclas adicionales**, selecciona **Vol+** y pulsa **Aceptar**.
3. Repite el proceso con la dirección hacia abajo y **Vol−**.
4. Pulsa **Guardar y aplicar** o **Ctrl + S**. Mantén pulsado **Guía** en Xbox o **PS** en DualSense y prueba ambas direcciones.

![Teclado con las teclas adicionales visibles y Vol+ seleccionado](docs/screenshots/volume-es.png)

Elige **Mantener** para repetir una tecla mientras mantienes pulsado el botón del mando. PadPal usa el retardo y la velocidad de repetición del teclado configurados en Windows.

En **Shift**, selecciona **Botón** para elegir qué botón mantener pulsado al usar los atajos.

Para identificar un botón extra, abre **Mando** y púlsalo para ver qué etiqueta se ilumina. Después, busca esa etiqueta en **Controles adicionales** de Escritorio o Shift.

### Si usas varios mandos

PadPal usa el primer mando activo hasta que lo desconectas. Guarda los cambios antes de cambiar de mando.

Activa **Configuración personalizada** en **Escritorio** o **Shift** para ajustar las dos capas de ese mando. Por ejemplo, puedes usar **Captura** para activar Shift en un Switch Pro y mantener **Guía** en Xbox. Si desactivas la opción, vuelves a los ajustes compartidos y PadPal conserva los tuyos por si quieres recuperarlos.

<details>
<summary>Importar o reparar un perfil</summary>

En **General → Avanzado → Importar perfil**, elige un archivo JSON de hasta 256 KiB. Un perfil completo sustituye la configuración predeterminada y los ajustes globales. Un perfil parcial solo actualiza los ajustes válidos que contiene.

La importación sustituye toda la configuración personalizada de cada mando incluido en el archivo. Los demás mandos conservan sus ajustes. Puedes deshacer la importación antes de guardar.

Usa **Reparar perfil** solo si confías en el archivo guardado. PadPal sustituye el archivo sin guardar una copia de seguridad. Conserva los ajustes válidos y restablece los demás a sus valores predeterminados. Si PadPal no puede leer el archivo, restaura todo el perfil predeterminado.

</details>

## Proyecto

PadPal nació como un proyecto personal a raíz de un problema bastante sencillo. Quería controlar mi PC desde el sofá con el mando que ya tenía, pero ninguna de las aplicaciones que probé era compatible con él. Mi intención era poder utilizarlo desde el momento en que encendía el ordenador, sin tener que recurrir al teclado y al ratón para iniciar sesión, aceptar un aviso de Windows o abrir un juego.

Por eso, desde el principio, una de mis prioridades ha sido ofrecer compatibilidad con la mayor variedad posible de mandos y permitir que cada persona adapte los controles a su manera de usar el ordenador.

Me encargo del diseño, la dirección del desarrollo y la revisión de cada cambio. También participo en la implementación del software junto con agentes de inteligencia artificial.

PadPal es software libre bajo la [licencia GPL 3.0](LICENSE). Si algo falla, puedes [abrir una incidencia](https://github.com/Wingtwz/PadPal/issues) indicando qué mando usas, cómo lo conectas y qué pasos permiten reproducir el problema.
