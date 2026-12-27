# راهنمای ساخت و اجرای YOOZ

این راهنما برای وضعیت فعلی پروژه است: فاز ۱۲، نامزد انتشار، به‌همراه
کارهای عملیاتی بعد از آن. YOOZ یک سرور
کاربردی جاوا است. هستهٔ شبکه و مدیریت با Rust نوشته شده، اجرای برنامهٔ
جاوا با JVM انجام می‌شود، و کنسول وب با TypeScript ساخته شده است.

YOOZ بایت‌کد جاوا را داخل Rust اجرا نمی‌کند. فایل JAR اجرایی به‌صورت
فرآیند جداگانهٔ JVM راه‌اندازی می‌شود. اگر همان JAR مربوط به Spring Boot
باشد و Tomcat توکار داشته باشد، آن Tomcat داخل خود برنامه باقی می‌ماند.

## ۱. پیش‌نیازها

روی ویندوز این ابزارها لازم است:

- Rust از طریق rustup. نسخهٔ قفل‌شده در `rust-toolchain.toml` برابر
  `1.100.1` است و در اولین اجرا خودکار نصب می‌شود.
- Visual Studio Build Tools با workload مربوط به MSVC C++، تا `link.exe`
  و Windows SDK در دسترس باشند.
- Java 21 JDK. مقدار `JAVA_HOME` را تنظیم کنید یا `java` را در `PATH`
  بگذارید.
- Maven برای ساخت JAR نمونه، runtime مربوط به WAR، و fixtureهای WAR.
- Node.js نسخهٔ ۲۰ یا جدیدتر برای ساخت کنسول.

بررسی سریع:

``` text
rustc --version
cargo --version
java -version
mvn -version
node --version
npm --version
```

اگر `cargo` لینکر را پیدا نکرد، دستورها را از **x64 Native Tools** یا
**Developer Command Prompt** اجرا کنید.

## ۲. مراحل پروژه

پروژه از فاز ۰ تا فاز ۱۲ جلو رفته است. هر فاز یک هدف مشخص داشته و بعد از
قبولی معیار پذیرش، فاز بعد شروع شده است.

| فاز | هدف | خروجی اصلی |
| --- | --- | --- |
| ۰ | پایه‌ریزی مخزن | workspace راست، CI، README |
| ۱ | هستهٔ HTTP | شنوندهٔ HTTP/1.1 و `/health` |
| ۲ | مسیریابی و پروکسی معکوس | ارسال درخواست به backend |
| ۳ | مدیر فرآیند جاوا | راه‌اندازی و نظارت JAR اجرایی |
| ۴ | API مدیریت و SQLite | `/api/v1` |
| ۵ | استقرار و نسخه‌ها | آپلود، فعال‌سازی، بازگشت نسخه |
| ۶ | کنسول | رابط وب تیره روی Management API |
| ۷ | سخت‌سازی و مشاهده‌پذیری | احراز هویت، RBAC، TLS، متریک |
| ۸ | طراحی WAR | تحقیق و ADR، بدون ادعای سازگاری |
| ۹ | ظرف Servlet اولیه | اجرای یک WAR محدود |
| ۱۰ | گسترش ظرف Servlet | فیلتر، نشست، multipart و زیرمجموعهٔ مستند |
| ۱۱ | کنسول چندسروره | ثبت چند نمونه YOOZ |
| ۱۲ | نامزد انتشار | بسته‌بندی، پشتیبان، runbook، گزارش‌ها |

جزئیات چک‌لیست فازها در `docs/PHASES.md` است.

## ۳. ساخت برای توسعه

از ریشهٔ مخزن، مثلاً `e:\yooz`:

``` text
cargo check --workspace
cargo fmt --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
```

ساخت فایل اجرایی نسخهٔ توسعه:

``` text
cargo build -p yooz-cli
```

خروجی این دستور `target\debug\yooz.exe` است.

ساخت فایل اجرایی نسخهٔ release:

``` text
cargo build -p yooz-cli --release
```

خروجی این دستور `target\release\yooz.exe` است.

اجرای موقت بدون کپی فایل:

``` text
cargo run -p yooz-cli -- --version
cargo run -p yooz-cli -- java detect
cargo run -p yooz-cli -- run --config ./yooz.toml
```

## ۴. ساخت کنسول

کنسول در زمان اجرا به Node.js نیاز ندارد. فایل‌های ایستا باید یک بار
ساخته شوند:

``` text
cd yooz-console
npm ci
npm run build
```

خروجی در `yooz-console\out` نوشته می‌شود. مسیر پیش‌فرض در `yooz.toml`
برابر `./yooz-console/out` است.

برای توسعهٔ خود کنسول:

``` text
cd yooz-console
npm run dev
```

در این حالت کنسول به `http://127.0.0.1:9090/api/v1` وصل می‌شود و YOOZ
باید از قبل در حال اجرا باشد.

## ۵. ساخت runtime و نمونه‌ها

برای اجرای WAR:

``` text
mvn -f yooz-runtime/pom.xml package
```

خروجی: `yooz-runtime\target\yooz-runtime.jar`

برای نمونهٔ Spring Boot:

``` text
mvn -f examples/sample-spring-boot/pom.xml -DskipTests package
```

برای fixtureهای WAR:

``` text
mvn -f examples/war-fixtures/pom.xml -DskipTests package
```

## ۶. اجرای سرور

۱. در صورت نیاز، بلوک‌های نمونه را در `yooz.toml` از حالت توضیح خارج
   کنید.
۲. اگر برنامه JAR یا WAR دارید، فایل را بسازید یا مسیر آن را تنظیم کنید.
۳. سرور را اجرا کنید:

``` text
cargo run -p yooz-cli -- run --config ./yooz.toml
```

یا با فایل ساخته‌شده:

``` text
.\target\release\yooz.exe run --config .\yooz.toml
```

پورت‌های پیش‌فرض:

- ترافیک برنامه: `http://127.0.0.1:8080`
- مدیریت و کنسول: `http://127.0.0.1:9090`

بررسی سلامت برنامه:

``` text
curl http://127.0.0.1:8080/health
```

پاسخ مورد انتظار:

``` json
{"status":"ok"}
```

وضعیت احراز هویت مدیریت:

``` text
curl http://127.0.0.1:9090/api/v1/auth/status
```

توقف سرور با Ctrl+C انجام شود تا JVMهای فرزند هم متوقف شوند. بستن اجباری
فرآیند می‌تواند JVM یتیم باقی بگذارد.

## ۷. ساخت کاربر مدیر و ورود به کنسول

رمز عبور پیش‌فرض وجود ندارد. اولین مدیر را از فرم bootstrap کنسول بسازید
یا:

``` text
$env:YOOZ_PASSWORD = "correct-horse-battery"
cargo run -p yooz-cli -- user create --username admin --role SUPER_ADMIN
```

بعد از ساخته‌شدن `yooz-console\out`، آدرس
`http://127.0.0.1:9090/` را باز کنید.

نقش‌ها: `SUPER_ADMIN`، `ADMINISTRATOR`، `DEVELOPER`، `OPERATOR`،
`VIEWER`.

## ۸. اجرای نمونه JAR

۱. JAR نمونه را بسازید.
۲. در `yooz.toml` بخش‌های `backends`، `routes` و `applications` مربوط به
   `sample` را از حالت توضیح خارج کنید.
۳. YOOZ را اجرا کنید.
۴. بعد از سالم شدن برنامه:

``` text
curl http://127.0.0.1:8080/hello
```

پاسخ مورد انتظار: `hello-from-jar`

## ۹. اجرای WAR

۱. runtime و fixture را بسازید.
۲. یکی از این دو راه را انتخاب کنید:
   - در `yooz.toml` برنامه را با `artifact_type = "WAR"` و مسیر `.war`
     تعریف کنید.
   - بعد از اجرای YOOZ، در کنسول Applications برنامه WAR را با مسیر فایل
     موجود روی سرور ثبت کنید، سپس در Deployments فایل `.war` را بارگذاری
     و Activate کنید.
۳. YOOZ فایل `yooz-runtime.jar` را کنار باینری، در
   `yooz-runtime\target\`، یا از `YOOZ_RUNTIME_JAR` پیدا می‌کند.

از CLI هم می‌توان بعد از login و تنظیم `YOOZ_TOKEN` این کار را انجام داد.
`deploy --activate` تا پایان فعال‌سازی صبر می‌کند؛ بعد برنامه را Start
کنید:

``` text
.\target\release\yooz.exe deploy --app hello --file examples\war-fixtures\minimal-hello\target\minimal-hello.war --activate
```

جزئیات این مرحله در `docs/fa/gozaresh-karhaye-jadid.md` آمده است.

پشتیبانی WAR یک زیرمجموعهٔ مستند است. این وضعیت به معنی سازگاری کامل
Jakarta Servlet نیست.

## ۱۰. ساخت بسته و فایل اجرایی قابل نصب

روی ویندوز:

``` text
powershell -File scripts/package.ps1
```

این اسکریپت کارهای زیر را انجام می‌دهد:

1. `cargo build -p yooz-cli --release`
2. ساخت کنسول
3. در صورت نیاز ساخت `yooz-runtime.jar`
4. نوشتن `dist\yooz-windows.zip`
5. نوشتن `dist\yooz-windows.zip.sha256`

محتوای بسته:

- `yooz.exe`
- `yooz-runtime.jar`
- `yooz.toml`
- `yooz-console\out`

نصب در یک پوشه:

``` text
powershell -File scripts/install.ps1 -Archive dist/yooz-windows.zip -Prefix C:\yooz
```

سپس از همان پوشه:

``` text
cd C:\yooz
$env:YOOZ_PASSWORD = "correct-horse-battery"
.\yooz.exe user create --config .\yooz.toml --username admin
.\yooz.exe run --config .\yooz.toml
```

روی Linux معادل‌ها `scripts/package.sh` و `scripts/install.sh` هستند.
بسته امضاشده نیست و ثبت سرویس ویندوز یا systemd پیاده نشده است.

## ۱۱. ارتقا، بازگشت، پشتیبان و بازیابی

قبل از این کارها سرور را متوقف کنید.

ارتقا:

``` text
powershell -File scripts/upgrade.ps1 -Archive dist/yooz-windows.zip -Prefix C:\yooz
```

بازگشت باینری:

``` text
powershell -File scripts/rollback.ps1 -Prefix C:\yooz
```

پشتیبان:

``` text
.\yooz.exe backup --config .\yooz.toml --output .\backup-1
```

بازیابی:

``` text
.\yooz.exe restore --config .\yooz.toml --input .\backup-1
```

جزئیات عملیاتی در `docs/13-operations-runbook.md` است.

## ۱۲. دستورهای CLI

``` text
yooz --help
yooz --version
yooz run --config yooz.toml
yooz java detect --config yooz.toml
yooz user create --config yooz.toml --username admin --role SUPER_ADMIN
yooz backup --config yooz.toml --output .\backup-1
yooz restore --config yooz.toml --input .\backup-1
```

رمز `user create` فقط از متغیر محیطی `YOOZ_PASSWORD` خوانده می‌شود.

## ۱۳. عیب‌یابی رایج

- اگر لینکر پیدا نشد، Build Tools ویندوز را نصب کنید و از Developer
  Command Prompt استفاده کنید.
- اگر Java پیدا نشد، `JAVA_HOME` را روی JDK 21 بگذارید و
  `yooz java detect` را اجرا کنید.
- اگر کنسول باز نشد، `npm run build` را اجرا کنید و وجود
  `yooz-console\out\index.html` را بررسی کنید.
- پورت مدیریت به‌صورت پیش‌فرض فقط روی loopback است. bind غیرمحلی بدون
  TLS مدیریت رد می‌شود.
- کلید ناشناخته در `yooz.toml` باعث رد شدن پیکربندی در شروع می‌شود.

## ۱۴. محدودیت‌های فعلی

- مجوز پروژه هنوز انتخاب نشده است.
- HTTP/2 پیاده نشده است.
- TCK مربوط به Servlet اجرا نشده است.
- Agent خروجی فقط طراحی شده است.
- YOOZ جایگزین کامل Tomcat یا Jetty اعلام نشده است.
