@echo off
"C:\Android\Sdk\ndk\27.2.12479018\toolchains\llvm\prebuilt\windows-x86_64\bin\clang.exe" --target=armv5te-linux-androideabi9 -Wl,-z,defs %*

