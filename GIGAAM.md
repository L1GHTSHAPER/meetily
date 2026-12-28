# Meetily GigaAM V4 for Windows

The live recording provider sends 16 kHz mono PCM16 to a loopback-only server on port 8765. It uses the Russian/English punctuated RNN-T model with an INT8 encoder from [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx/releases/tag/asr-models). The server checks the archive SHA-256 before extraction. Model files are stored under gigaam/models and excluded from Git. The first run requires internet access and uv. No cloud transcription key is needed. Anyone on the same PC who can connect to the port can submit audio.

## Windows build

Follow docs/BUILDING.md for native prerequisites, pnpm 9.15.9 and llama-helper staging. Build the web assets with pnpm build in frontend, then run cargo build -p meetily --features tauri/custom-protocol from the repository root. Copy target/debug/meetily.exe and llama-helper.exe, the bundled ffmpeg.exe (remove the target suffix), the ONNX Runtime DLLs and licenses, frontend/src-tauri/templates, gigaam/ and Launch-GigaAM.cmd into one folder.

Run meetily.exe directly. On Windows, Meetily starts the local server without a console when GigaAM is selected at launch or a recording requires it. If startup fails, check %TEMP%/meetily-gigaam-startup.log and ensure uv.exe is on PATH. Choose Use GigaAM V4 on the welcome screen or select GigaAM under Settings > Transcription. The profile uses com.meetily.gigaam. To stop the server, exit Meetily from the tray. For development, run gigaam/Start.cmd to start the server alone. The stock Whisper and Parakeet options remain available. Summary models need separate configuration. Import and retranscription do not use GigaAM.

## Windows audio sources

In Settings > Recordings, choose a primary microphone and system output. Under Additional audio sources, check any other microphones or playback devices to capture. Selections are saved for subsequent recordings. A selected playback device captures the sound routed to that device. Selecting both a virtual mix and its underlying source can cause an echo.

The recorder combines the streams on one 48 kHz timeline before saving and speech detection. It does not create separate tracks. If an additional device is disconnected, reconnect it or clear its checkbox before starting. Change selections between meetings. The original two-device pipeline remains in use when no extra sources are selected.

Run the mixer tests with `cargo test -p meetily --features tauri/custom-protocol --lib windows_mix` on Windows.

## Test

Start the server. Set GIGAAM_TEST_PCM to a raw signed 16-bit little-endian 16 kHz mono recording containing the Russian word пятница. Run cargo test -p meetily --features tauri/custom-protocol --lib russian_speech -- --ignored. The test checks the live Rust provider against the actual decoder.
