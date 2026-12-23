# Microsoft Store listing

What goes into Partner Center for Aedo. Paste it as written. The text for each field is in English and in Spanish.

## Product identity

- **Name to reserve:** Aedo. If it is taken, fall back to "Aedo – Dictation".
- **Packaging:** Partner Center then shows _Package/Identity/Name_, _Publisher_ and _PublisherDisplayName_. Pass them to `packaging/build-release.ps1` as `-MsixName`, `-MsixPublisher` and `-MsixPublisherDisplayName`, and upload the `.msix` it builds. The Store signs it.
- **Store ID:** the 12-character ID goes in `site/` as `STORE_PRODUCT_ID`.

## Properties

- **Category:** Productivity. **Subcategory:** none.
- **Privacy policy URL:** the published `site/privacy.html`.
- **Website:** the published `site/`.
- **Support contact:** the contact in `site/privacy.html`.
- **System requirements:**

  |          | Required     | Recommended                           |
  | -------- | ------------ | ------------------------------------- |
  | Memory   | 8 GB         | 16 GB                                 |
  | Graphics | none         | any graphics card with Vulkan support |
  | Input    | a microphone |                                       |

- **This product accesses, collects or transmits personal information:** yes. It only accesses (the microphone, and screen text through accessibility) and transmits nothing. The policy says so.

## Age rating

Answer the IARC questionnaire with: no violence, no user interaction with other users, no sharing of location, no purchases. The usual result is 3+ / Everyone.

## Submission options: restricted capability

Partner Center asks why the package needs **runFullTrust**:

> Aedo is a Win32 desktop app (Tauri) packaged as MSIX. It needs full trust for system-wide dictation and read-aloud in any app:
>
> - a global keyboard shortcut;
> - reading the focused text and the text selection through UI Automation;
> - pasting into the app the user is typing in;
> - capturing one browser's audio (process loopback) to transcribe a voice message the user asks for.
>
> Everything runs on the device, and no user content is transmitted.

## Store policy 10.2.2: code the app downloads

Paste this into the description's last paragraph and into the submission notes:

> On first use, Aedo downloads its speech model and its read-aloud voice and engine (ONNX Runtime, espeak-ng). Only if the user turns them on, it also downloads a local text-cleanup model and description models, with llama.cpp's server to run them. Downloads come from fixed addresses on huggingface.co, github.com and files.pythonhosted.org, and each file is checked against its SHA-256 before use. They run only on the device.

## Description

### English

**Short description**

> Talk to type and hear any text read aloud, in any app. It runs on your computer, so nothing you say leaves it.

**Description**

> Aedo turns your voice into text wherever you are typing: email, chat, documents, the browser. Hold Ctrl + Windows, talk, and let go. To hear text instead, select it and tap Alt + Windows.
>
> Everything runs on your own computer. There is no account, no subscription, no ads and no analytics, and what you say is never sent anywhere. It works without a graphics card, and is faster with one.
>
> - Dictation in 25 languages, including English and Spanish, with automatic language detection
> - Natural read-aloud voices for selected text
> - Spells the names and words on your screen correctly
> - Turns voice messages and videos from WhatsApp Web and Instagram into text (Windows + Alt + V)
> - A History of everything you dictated, kept on your computer
>
> (Then the downloads paragraph from Store policy 10.2.2 above.)

**Features** (one per line)

```
Talk to type in any app
Hear selected text read aloud
Runs on your computer: nothing you say leaves it
Works without a graphics card
English, Spanish and 23 more languages
Voice messages and videos into text
```

**Keywords**

```
dictation, speech to text, voice typing, text to speech, read aloud, transcription, private, offline
```

### Español

**Descripción breve**

> Habla para escribir y escucha cualquier texto en voz alta, en cualquier app. Funciona en tu ordenador, así que nada de lo que dices sale de él.

**Descripción**

> Aedo convierte tu voz en texto allí donde estés escribiendo: correo, chats, documentos, el navegador. Mantén pulsado Ctrl + Windows, habla y suelta. Para oír un texto, selecciónalo y toca Alt + Windows.
>
> Todo funciona en tu propio ordenador. No hay cuentas, ni suscripciones, ni anuncios, ni analíticas, y lo que dices nunca se envía a ningún sitio. Funciona sin tarjeta gráfica, y con ella va más rápido.
>
> - Dictado en 25 idiomas, entre ellos español e inglés, con detección automática del idioma
> - Voces naturales para leer en voz alta el texto seleccionado
> - Escribe bien los nombres y palabras que hay en tu pantalla
> - Convierte en texto los mensajes de voz y vídeos de WhatsApp Web e Instagram (Windows + Alt + V)
> - Un Historial de todo lo que dictaste, guardado en tu ordenador
>
> La primera vez, Aedo descarga su modelo de voz y su voz de lectura con su motor (ONNX Runtime, espeak-ng). Solo si los activas, también descarga un modelo local de limpieza de texto y modelos de descripción, con el servidor de llama.cpp para ejecutarlos. Las descargas vienen de direcciones fijas en huggingface.co, github.com y files.pythonhosted.org, y cada archivo se comprueba con su SHA-256 antes de usarlo. Solo se ejecutan en el dispositivo.

**Características**

```
Habla para escribir en cualquier app
Escucha en voz alta el texto seleccionado
Funciona en tu ordenador: nada de lo que dices sale de él
Funciona sin tarjeta gráfica
Español, inglés y 23 idiomas más
Mensajes de voz y vídeos convertidos en texto
```

**Palabras clave**

```
dictado, voz a texto, escribir con la voz, texto a voz, leer en voz alta, transcripción, privado, sin conexión
```

## Screenshots

At least one, 1366×768 or larger:

1. the panel's home page;
2. the onboarding "Try it!" step with a dictated sentence;
3. a voice-message card.

Take them on the owner's PC from the installed package, with no personal text on screen.
