# Uso de hosts remotos (remote-sync)

TokenWatch puede sumar el uso de Claude Code generado en otros equipos (misma
cuenta) como proyectos separados. Un script trae por SSH solo los campos de uso y
la app los ingiere junto al uso local. El script corre fuera de la app.

## Qué copia

Por cada mensaje del asistente: tipo, ids (`message.id`, `requestId`, sesión),
modelo, los cuatro conteos de tokens, `timestamp`, `cwd` y rama. **Nunca** copia el
contenido de los mensajes: el filtro es una lista blanca de campos y descarta lo
demás, además de las líneas incompletas o inválidas.

Requisitos en el host: `bash`, `jq`, `tar` y `find`. No se instala nada en el host.

## Requisitos en el Mac

- Un alias SSH ya configurado (`~/.ssh/config`) para el mismo usuario que corre
  Claude Code en el host. Pruébalo primero:

  ```sh
  ssh -o BatchMode=yes remote-host-1 true
  ```

- El script **no enciende** hosts. Si el `ProxyCommand` del alias arranca la
  instancia, el sync la encendería: usa un alias que no lo haga. Con el host
  apagado, el sync registra "no disponible" y sigue.

### Alias SSH con EC2 Instance Connect (sin llaves en el host)

Para quien accede al host solo por SSM y no tiene llaves instaladas en él.

1. Crea una llave dedicada, sin passphrase:

   ```sh
   ssh-keygen -t ed25519 -N '' -C remote-sync -f ~/.ssh/remote-sync
   ```

2. Agrega el alias a `~/.ssh/config` (reemplaza los valores entre `<...>`):

   ```sshconfig
   Host remote-host-1
     HostName <instance-id>
     HostKeyAlias remote-host-1
     User <usuario-del-host>
     IdentityFile ~/.ssh/remote-sync
     IdentitiesOnly yes
     StrictHostKeyChecking accept-new
     ProxyCommand sh -c "aws ec2-instance-connect send-ssh-public-key --instance-id %h --availability-zone <az> --instance-os-user <usuario-del-host> --ssh-public-key file://$HOME/.ssh/remote-sync.pub --profile <profile> --region <region> >/dev/null && aws ssm start-session --target %h --profile <profile> --region <region> --document-name AWS-StartSSHSession --parameters portNumber=%p"
   ```

Cómo funciona: en cada conexión se sube la llave pública al host por 60 s y se
entra por SSM; no queda nada instalado en el host. `aws ssm start-session` no
enciende la instancia. Hace falta:

- Credenciales AWS vigentes. Si caducan, el sync registra "no disponible".
- Que el host acepte Instance Connect: paquete `ec2-instance-connect` instalado y
  permiso IAM `ec2-instance-connect:SendSSHPublicKey`.

`%d` **no** es un token válido en `ProxyCommand`; por eso se usa `$HOME`.

Pruébalo con el host ya encendido:

```sh
ssh -o BatchMode=yes remote-host-1 true
```

## Instalación

Copia los dos scripts juntos:

```sh
mkdir -p ~/.local/share/tokenwatch/remote-sync
cp packages/app/scripts/remote-sync/{sync,export}.sh ~/.local/share/tokenwatch/remote-sync/
chmod +x ~/.local/share/tokenwatch/remote-sync/*.sh
```

## Configuración

Crea `~/Library/Application Support/com.tokenwatch.TokenWatch/hosts.conf`, una línea
por host: `<nombre> <alias-ssh>`. Las líneas vacías y las que empiezan con `#` se
ignoran.

```text
# nombre  alias-ssh
remote-host-1  remote-host-1
```

El nombre es la etiqueta visible (`<proyecto> · remote-host-1`). Cambiarlo después
crea un origen nuevo y **no** renombra el historial: la deduplicación conserva las
filas con el nombre anterior.

## Ejecución manual

```sh
~/.local/share/tokenwatch/remote-sync/sync.sh
```

La primera vez importa todo el historial disponible; después solo las sesiones
modificadas. Los archivos quedan en `sources/<nombre>/claude/` y la app los toma en
su siguiente ciclo (~30 s). Respalda `tokenwatch.db` antes de abrir una versión con
la migración v9 (no tiene migración inversa).

## Cada 15 minutos (launchd)

Guarda como `~/Library/LaunchAgents/com.tokenwatch.remote-sync.plist` (reemplaza
`/Users/TU_USUARIO`):

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>com.tokenwatch.remote-sync</string>
  <key>ProgramArguments</key>
  <array>
    <string>/bin/bash</string>
    <string>/Users/TU_USUARIO/.local/share/tokenwatch/remote-sync/sync.sh</string>
  </array>
  <key>StartInterval</key><integer>900</integer>
  <key>RunAtLoad</key><true/>
  <key>ProcessType</key><string>Background</string>
  <key>EnvironmentVariables</key>
  <dict>
    <key>PATH</key><string>/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin</string>
  </dict>
  <key>StandardOutPath</key><string>/Users/TU_USUARIO/Library/Logs/tokenwatch-remote-sync.log</string>
  <key>StandardErrorPath</key><string>/Users/TU_USUARIO/Library/Logs/tokenwatch-remote-sync.log</string>
</dict>
</plist>
```

launchd no hereda tu `PATH`, por eso se declara (el `ProxyCommand` del alias puede
necesitarlo).

```sh
launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/com.tokenwatch.remote-sync.plist
launchctl bootout gui/$(id -u) ~/Library/LaunchAgents/com.tokenwatch.remote-sync.plist
```

## Problemas

- Código 3: falta `jq` en el host. Código 4: no existe `~/.claude/projects` (revisa
  el usuario del alias). Código 5: falló el filtro sobre un archivo de sesión.
- "no disponible" también aparece con credenciales vencidas o una llave sin agente,
  no solo con el host apagado.
- El log puede incluir stderr de `ssh` con datos del `ProxyCommand`: no lo pegues en
  issues públicas.
- Para volver a copiar todos los archivos, borra `sources/<nombre>/.cursor`.

## Presupuestos

Los proyectos remotos aparecen como `"<proyecto> · <host>"`. Su costo cuenta en el
total; hasta que los asignes a un grupo en el editor de grupos caen en "otros".

## Desinstalar

Descarga el LaunchAgent (`bootout`), borra el plist, los scripts y
`sources/<nombre>/`. Las filas ya ingeridas permanecen en la base de datos.
