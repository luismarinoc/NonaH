# Publicar NonaH en Dokploy

Esta guía es para hacerla desde el panel de Dokploy, sin escribir comandos.
Son dos cosas: primero la base de datos, después la aplicación.

## 1. La base de datos

1. En Dokploy, entrá al proyecto (o creá uno nuevo y llamalo **NonaH**).
2. Tocá **Create Service** y elegí **Database → PostgreSQL**.
3. Completá:
   - **Name**: `nonah-db`
   - **Database Name**: `nonah`
   - **Database User**: `nonah`
   - **Database Password**: poné una clave larga, de al menos 20 caracteres.
     Guardala: la vas a necesitar en el paso 2.
   - **Docker Image**: dejá la versión 16 o superior.
4. Tocá **Create** y después **Deploy**.
5. Cuando quede verde, entrá a la pestaña **Environment** o **Credentials** del
   servicio y copiá la **Internal Connection URL**. Es un texto que empieza con
   `postgresql://` y termina en `/nonah`. Esa dirección es la que usa la app.

## 2. La aplicación

1. Volvé al proyecto y tocá **Create Service → Application**.
2. **Name**: `nonah`.
3. En **Provider** elegí **GitHub**:
   - Si es la primera vez, Dokploy te va a pedir conectar tu cuenta de GitHub.
     Aceptá y dale acceso al repositorio **NonaH**.
   - **Repository**: `luismarinoc/NonaH`
   - **Branch**: `design/polish`
4. En **Build Type** elegí **Dockerfile**. En **Docker File** dejá `Dockerfile`.
5. Andá a la pestaña **Environment** y pegá esto, cambiando lo que está en
   mayúsculas:

```
APP_ENV=production
PORT=8080
BIND_ADDRESS=0.0.0.0
DATABASE_URL=PEGÁ_ACÁ_LA_DIRECCIÓN_DEL_PASO_1
APP_URL=https://nonah.midominio.cl
SESSION_SECRET=ELEGÍ_UNA_CLAVE_LARGA_DE_32_O_MÁS_CARACTERES
BOOTSTRAP_ADMIN_USERNAME=admin
BOOTSTRAP_ADMIN_PASSWORD=ELEGÍ_UNA_CLAVE_DE_12_O_MÁS
```

   En `APP_URL`, poné la dirección completa de tu dominio con `https://`, la
   misma que vas a configurar en **Domains**. Para `SESSION_SECRET`, elegí una
   clave distinta de la del administrador y de al menos 32 caracteres. No
   necesitás una base de datos de pruebas para publicar la aplicación.

6. En **Domains**, tocá **Add Domain**:
   - **Host**: tu dominio, por ejemplo `nonah.midominio.cl`
   - **Port**: `8080`
   - Activá **HTTPS** y dejá **Certificate: Let's Encrypt**.
7. Tocá **Deploy**. La primera vez tarda varios minutos: está compilando.

## 3. Entrar por primera vez

1. Abrí tu dominio en el navegador.
2. Entrá con el usuario y la clave que pusiste en `BOOTSTRAP_ADMIN_*`.
3. La app te va a pedir cambiar la clave. Cambiala.
4. Creá la empresa, las sucursales, la carta y los usuarios.

La base arranca vacía: los datos de tu Mac no se copian solos. Si querés
llevarlos, pedímelo y te preparo el traslado aparte.

## Si algo falla

- **Falla al construir**: copiame el error que muestra Dokploy en **Logs** de la
  pestaña de despliegue. El Dockerfile no se pudo probar antes, porque la Mac
  no tiene Docker instalado.
- **Arranca y se cae sola**: casi siempre es `DATABASE_URL` mal pegada. Revisá
  que sea la **interna** del paso 1, no la pública.
- **"configuration error"**: falta alguna de las variables del paso 5.

## Después, el dominio con Cloudflare

Esto es opcional y gratis. Si ponés tu dominio en Cloudflare, ganás HTTPS,
protección y velocidad sin tocar la app. Pedímelo cuando tengas el dominio y te
dejo esos pasos.
