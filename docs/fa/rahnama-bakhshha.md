# راهنمای بخش‌ها، فناوری‌ها و فایل‌های YOOZ

این سند توضیح می‌دهد هر بخش پروژه چه مسئولیتی دارد، با چه فناوری ساخته
شده، و فایل‌های اصلی چه کاری انجام می‌دهند.

## ۱. تصویر کلی

YOOZ سه صفحهٔ کاری جدا دارد:

1. **صفحهٔ داده:** پذیرش درخواست برنامه، TLS، HTTP، مسیریابی و پروکسی.
2. **صفحهٔ مدیریت:** پیکربندی، کاربران، استقرار، متریک، لاگ و API.
3. **صفحهٔ اجرای جاوا:** JVM برای JAR اجرایی و runtime مربوط به WAR.

مسیر درخواست برنامه SQLite یا فایل پیکربندی را در هر درخواست نمی‌خواند.
کنسول فقط کلاینت Management API است و فایل سرور، پایگاه داده یا حافظهٔ
فرآیند را مستقیم نمی‌خواند.

``` text
مرورگر / کلاینت
    |  ترافیک برنامه :8080
    v
yooz-core  --->  JAR اجرایی یا runtime مربوط به WAR
    ^
    |  مدیریت :9090
کنسول  --->  yooz-api  --->  yooz-manager
                 |
               SQLite
```

## ۲. فناوری‌ها

| بخش | زبان / ابزار | نقش |
| --- | --- | --- |
| هسته و مدیریت | Rust 1.100.1، Tokio، Hyper، rustls | شبکه، TLS، API، نظارت فرآیند |
| فراداده | SQLite از طریق rusqlite | کاربران، برنامه‌ها، استقرار، عملیات، ممیزی |
| کنسول | Next.js 15، React 19، TypeScript، Tailwind 4 | رابط مدیریت |
| runtime مربوط به WAR | Java 21، Maven | ظرف Servlet متعلق به YOOZ |
| نمونه‌ها | Maven، Spring Boot | JAR و WAR آزمایشی |
| بسته‌بندی | PowerShell و Bash | ساخت zip/tar و نصب |

تصمیم‌های معماری در `docs/adr/` ثبت شده‌اند:

- ADR-001: Rust برای هستهٔ شبکه و مدیریت
- ADR-002: Java برای اجرای JVM و runtime مربوط به Servlet
- ADR-003: هر JAR اجرایی یک فرآیند فرزند JVM است
- ADR-004: هر WAR در JVM جدا اجرا می‌شود
- ADR-005: کنسول هم توکار و هم مستقل است
- ADR-006: فراداده در SQLite
- ADR-007: پل WAR روی HTTP حلقهٔ محلی با توکن
- ADR-008: Agent خروجی برای مقیاس بعدی؛ هنوز پیاده نشده

## ۳. فایل‌های ریشه

| فایل | وظیفه |
| --- | --- |
| `README.md` | معرفی پروژه و شروع سریع |
| `AGENTS.md` | قوانین اجباری کار عامل‌های کدنویسی |
| `CONTRIBUTING.md` | پیش‌نیازها و دستورهای محلی |
| `CURSOR-START-HERE.md` | متن شروع کار در Cursor |
| `Cargo.toml` | تعریف workspace راست و نسخه‌های مشترک وابستگی |
| `Cargo.lock` | قفل نسخهٔ crateها |
| `rust-toolchain.toml` | نسخهٔ قفل‌شدهٔ Rust و ابزارهای fmt/clippy |
| `rustfmt.toml` | قالب‌بندی کد Rust |
| `clippy.toml` | تنظیم lint |
| `yooz.toml` | پیکربندی نمونهٔ سرور |
| `.github/workflows/ci.yml` | بررسی CI برای Rust، بسته‌بندی و کنسول |
| `.gitignore` | فایل‌های تولیدشده که نباید وارد مخزن شوند |

## ۴. `yooz-core`

زبان: Rust. مسئولیت: شنوندهٔ برنامه، HTTP/1.1، محدودیت‌ها، TLS،
مسیریابی و پروکسی معکوس.

| فایل | کار |
| --- | --- |
| `src/lib.rs` | نقطهٔ ورود کتابخانه و خروجی عمومی |
| `src/config.rs` | خواندن و اعتبارسنجی `yooz.toml` |
| `src/server.rs` | پذیرش اتصال، خاموشی تدریجی، اتصال مدیریت نیست |
| `src/http.rs` | تجزیهٔ HTTP، شناسهٔ درخواست، محدودیت سرآیند و بدنه |
| `src/routing.rs` | تطبیق مسیر و snapshot تغییرناپذیر مسیرها |
| `src/proxy.rs` | ارسال درخواست به backend و جریان پاسخ |
| `src/tls.rs` | بارگذاری گواهی و خاتمهٔ TLS |
| `src/metrics.rs` | متریک محدود درخواست‌ها |
| `src/error.rs` | خطاهای ساخت‌یافتهٔ هسته |
| `tests/` | آزمون یکپارچهٔ HTTP، پروکسی و TLS |

این crate فرآیند جاوا را مدیریت نمی‌کند و به SQLite وصل نمی‌شود.

## ۵. `yooz-manager`

زبان: Rust. مسئولیت: تشخیص Java، اجرای JAR/WAR، سلامت، لاگ و چرخهٔ عمر
فرآیند.

| فایل | کار |
| --- | --- |
| `src/lib.rs` | خروجی عمومی مدیر فرآیند |
| `src/java.rs` | پیدا کردن Java و نسخه |
| `src/process.rs` | راه‌اندازی فرآیند فرزند بدون shell |
| `src/supervisor.rs` | شروع، توقف، راه‌اندازی مجدد و backoff |
| `src/health.rs` | بررسی سلامت برنامه |
| `src/logs.rs` | گرفتن stdout/stderr با بافر محدود |
| `src/redact.rs` | پنهان کردن رمز و مقدار حساس در لاگ |
| `src/war.rs` | اعتبارسنجی WAR و اجرای `yooz-runtime.jar` |
| `src/error.rs` | خطاهای مدیر |
| `tests/lifecycle.rs` | آزمون چرخهٔ عمر JAR |
| `tests/war.rs` | آزمون اجرای WAR و جداسازی |

JAR اجرایی یعنی YOOZ دستور `java -jar` را به‌صورت فرآیند فرزند اجرا
می‌کند. اگر برنامه سرور توکار داشته باشد، همان سرور داخل JVM برنامه
می‌ماند.

## ۶. `yooz-api`

زبان: Rust. مسئولیت: Management API نسخهٔ `/api/v1`، احراز هویت، SQLite،
استقرار، متریک مدیریت، سرو کنسول توکار، و پشتیبان‌گیری.

| فایل | کار |
| --- | --- |
| `src/lib.rs` | راه‌اندازی API و خروجی‌های عمومی |
| `src/server.rs` | شنوندهٔ مدیریت، TLS مدیریت، CORS |
| `src/routes.rs` | مسیرهای HTTP مربوط به API |
| `src/models.rs` | مدل‌های JSON |
| `src/store.rs` | دسترسی SQLite و مهاجرت طرح |
| `src/auth.rs` | هش Argon2id، نشست، نقش‌ها |
| `src/guard.rs` | کنترل دسترسی و محدودیت ورود |
| `src/artifact.rs` | اعتبارسنجی JAR/WAR، checksum، جلوگیری از zip-slip |
| `src/backup.rs` | پشتیبان و بازیابی پایگاه داده و artifact |
| `src/console.rs` | سرو فایل‌های ایستای کنسول |
| `src/events.rs` | جریان رویداد SSE |
| `src/process_metrics.rs` | جدا کردن مصرف حافظهٔ Core و JVM |
| `src/error.rs` | پاکت خطای JSON |
| `src/timeutil.rs` | زمان UTC |
| `migrations/*.sql` | طرح پایگاه داده از نسخهٔ اول تا هویت سرور |
| `openapi/openapi.json` | قرارداد OpenAPI |
| `tests/` | آزمون قرارداد API، استقرار و کنسول |

مسیرهای اصلی API:

- سیستم: `/api/v1/system/info`، سلامت، متریک، پیکربندی سانسورشده
- برنامه‌ها: فهرست، ساخت، شروع، توقف، راه‌اندازی مجدد، لاگ
- استقرار: آپلود، فعال‌سازی، بازگشت
- عملیات ناهمگام با پاسخ `202`
- رویدادها با SSE
- ورود، bootstrap و وضعیت احراز هویت

به‌جز ورود، bootstrap و status، بقیهٔ مسیرهای مدیریت احراز هویت لازم
دارند. bind پیش‌فرض مدیریت `127.0.0.1:9090` است.

## ۷. `yooz-cli`

زبان: Rust. نام باینری: `yooz`. این برنامه هسته، API و مدیر را به هم
وصل می‌کند.

| فایل | کار |
| --- | --- |
| `src/main.rs` | دستورهای `run`، `java detect`، `user create`، `backup`، `restore`، `login`، `apps`، `deploy` |
| `src/management.rs` | کلاینت HTTP حلقهٔ محلی برای Management API |
| `tests/run.rs` | اجرای سرور و `/health` |
| `tests/version.rs` | نسخه و تشخیص Java |
| `tests/war.rs` | اجرای WAR از CLI |
| `tests/backup.rs` | رفت‌وبرگشت پشتیبان و بازیابی |
| `tests/management.rs` | وجود دستورهای مدیریتی و نیاز به توکن |

خروجی ساخت:

- توسعه: `target\debug\yooz.exe`
- انتشار: `target\release\yooz.exe`

## ۸. `yooz-runtime`

زبان: Java 21. خروجی: `yooz-runtime\target\yooz-runtime.jar`.

این فرآیند برای یک WAR ساخته می‌شود. YOOZ آن را روی loopback اجرا
می‌کند و با سرآیندهای `X-YOOZ-Runtime-Protocol: 1` و
`X-YOOZ-Runtime-Token` به آن درخواست می‌فرستد. سلامت runtime در
`/__yooz/health` است.

| فایل | کار |
| --- | --- |
| `YoozRuntime.java` | نقطهٔ شروع فرآیند |
| `RuntimeServer.java` | سرور HTTP حلقهٔ محلی |
| `WarContainer.java` | بارگذاری WAR و چرخهٔ عمر برنامه |
| `WarArchives.java` | خواندن و استخراج امن آرشیو |
| `WebAppClassLoader.java` | classloader جدا برای هر برنامه |
| `WebXml.java` | خواندن `web.xml` |
| `AnnotationScanner.java` و `ClassFileAnnotations.java` | پیدا کردن annotationها |
| `MinimalServletContext.java` | پیاده‌سازی محدود ServletContext |
| `ExchangeRequest.java` و `ExchangeResponse.java` | تبدیل درخواست/پاسخ |
| `ApplicationFilterChain.java` | زنجیرهٔ فیلتر |
| `SessionImpl.java` و `SessionManager.java` | نشست و کوکی |
| `MultipartSupport.java` | آپلود چندبخشی |
| `AsyncContextImpl.java` | async محدود |
| `Realm.java` | امنیت BASIC با `WEB-INF/yooz-realm.properties` |
| `Unsupported.java` | رد صریح قابلیت پشتیبانی‌نشده |
| `pom.xml` | ساخت Maven و shade کردن Servlet API |

این runtime متعلق به YOOZ است. Tomcat یا Jetty وابستگی تولید آن نیست.
زیرمجموعهٔ فعلی شامل فیلتر، listener، نشست، صفحهٔ خوشامد و خطا،
multipart، async محدود و BASIC است. HTTP/2 و TCK در محدودهٔ فعلی نیستند.

## ۹. `yooz-console`

زبان: TypeScript. فناوری: Next.js با خروجی ایستا.

کنسول دو حالت دارد:

- **توکار:** فایل‌های `out/` را خود YOOZ روی پورت مدیریت سرو می‌کند.
- **مستقل:** چند سرور را ثبت می‌کند و به Management API هر سرور وصل
  می‌شود. آدرس غیر loopback باید HTTPS باشد.

| مسیر | کار |
| --- | --- |
| `src/app/page.tsx` | صفحهٔ نمای کلی |
| `src/app/servers/page.tsx` | فهرست و ثبت سرورها |
| `src/app/applications/page.tsx` | فهرست و ثبت برنامه‌های JAR و WAR |
| `src/app/applications/view/page.tsx` | جزئیات یک برنامه |
| `src/app/deployments/page.tsx` | بارگذاری JAR یا WAR و فعال‌سازی |
| `src/app/monitoring/page.tsx` | متریک‌های Core و JVM و تاریخچه درخواست |
| `src/app/logs/page.tsx` | لاگ نگهداشته‌شده برنامه |
| `src/app/audit/page.tsx` | ممیزی برای نقش مدیر |
| `src/app/configuration/page.tsx` | پیکربندی سانسورشده سرور |
| `src/components/shell.tsx` | قاب صفحه، منو و نوار بالا |
| `src/components/login-form.tsx` | ورود و bootstrap |
| `src/lib/api.ts` | کلاینت `/api/v1` |
| `src/lib/session.ts` | نشست و توکن |
| `src/lib/servers.ts` | ثبت سرورها در مرورگر |
| `src/lib/permissions.ts` | نمایش عملیات بر اساس نقش؛ مجوز واقعی سمت سرور است |
| `package.json` | وابستگی‌ها و اسکریپت‌های lint/test/build |
| `next.config.ts` | خروجی ایستا `export` |
| `public/brand/` | لوگو، آیکون، favicon و پوستر برند |
| `src/components/brand.tsx` | نمایش دارایی‌های برند در کنسول |

فهرست سرورها در `localStorage` و توکن هر سرور در `sessionStorage`
نگهداری می‌شود. اگر سرور قطع باشد، در فهرست می‌ماند و وضعیت
`DISCONNECTED` نشان داده می‌شود.

## ۱۰. `examples`

| مسیر | کار |
| --- | --- |
| `examples/sample-spring-boot/` | JAR نمونه که روی پورت جدا گوش می‌دهد |
| `examples/war-fixtures/minimal-hello` | WAR ساده با `web.xml` |
| `examples/war-fixtures/annotated-hello` | WAR با `@WebServlet` |
| `examples/war-fixtures/static-files` | فایل ایستا |
| `examples/war-fixtures/isolation-a` و `isolation-b` | نام کلاس یکسان با پاسخ متفاوت |
| `examples/war-fixtures/phase10-suite` | مجموعهٔ قابلیت‌های فاز ۱۰ |
| `examples/war-fixtures/malformed` | آرشیوهای نامعتبر برای آزمون امنیت |

## ۱۱. `scripts`

| فایل | کار |
| --- | --- |
| `package.ps1` / `package.sh` | ساخت بستهٔ ویندوز یا لینوکس و SHA-256 |
| `install.ps1` / `install.sh` | نصب بسته در یک پیشوند |
| `upgrade.ps1` / `upgrade.sh` | تعویض باینری با حفظ داده و پیکربندی |
| `rollback.ps1` / `rollback.sh` | بازگرداندن باینری قبلی از `rollback/` |
| `release-ops.ps1` | کاوش نصب، ارتقا، بازگشت، پشتیبان و بازیابی روی ویندوز |
| `load-soak.ps1` | اندازه‌گیری بار و soak روی `/health` |
| `phase-8-process-model.ps1` / `.sh` | کاوش مدل فرآیند فاز ۸ |
| `build-malformed-war-fixtures.ps1` | ساخت WARهای نامعتبر |

## ۱۲. `docs`

| مسیر | کار |
| --- | --- |
| `docs/00-project-charter.md` | چشم‌انداز و مرز محصول |
| `docs/01-architecture.md` | معماری سه صفحه |
| `docs/02-rust-core.md` | مشخصات هستهٔ Rust |
| `docs/03-java-runtime-and-war.md` | اجرای جاوا و WAR |
| `docs/04-management-api.md` | قرارداد API |
| `docs/05-console-ui.md` | مشخصات رابط کنسول |
| `docs/06-security.md` | الزامات امنیتی |
| `docs/07-configuration-and-operations.md` | طرح پیکربندی و عملیات |
| `docs/08-testing-and-benchmarks.md` | راهبرد آزمون |
| `docs/09-data-model-and-state-machines.md` | مدل داده و وضعیت‌ها |
| `docs/10-development-workflow.md` | گردش کار توسعه |
| `docs/11-war-container-design.md` | طراحی ظرف WAR |
| `docs/12-multi-server-console.md` | کنسول چندسروره |
| `docs/13-operations-runbook.md` | نصب، ارتقا، پشتیبان |
| `docs/PHASES.md` | نقشهٔ فازها |
| `docs/compatibility-matrix.md` | قابلیت‌های اعلام‌شده و شواهد |
| `docs/war-compatibility-matrix.md` | محدودهٔ دقیق WAR |
| `docs/release-notes.md` | یادداشت انتشار و محدودیت‌ها |
| `docs/adr/` | تصمیم‌های معماری |
| `docs/phases/` | شرح هر فاز |
| `docs/reports/` | گزارش آزمون، امنیت، مجوز و کارایی |
| `docs/fa/` | همین راهنماهای فارسی |

## ۱۳. پوشه‌های تولیدشده در زمان اجرا

این پوشه‌ها معمولاً بعد از اجرا یا ساخت ساخته می‌شوند:

| مسیر | محتوا |
| --- | --- |
| `target/` | خروجی کامپایل Rust |
| `yooz-console/out/` | خروجی ایستای کنسول |
| `yooz-runtime/target/` | JAR مربوط به runtime |
| `data/` | پایگاه SQLite، artifact و staging |
| `logs/` | لاگ برنامه |
| `dist/` | بسته‌های ساخته‌شده |

`data/` و `logs/` را قبل از ارتقا یا بازیابی نگه دارید. بازیابی فقط وقتی
انجام می‌شود که سرور متوقف باشد و پایگاه داده قفل نباشد.

## ۱۴. جریان یک درخواست برنامه

1. کلاینت به پورت برنامه وصل می‌شود.
2. در صورت پیکربندی، TLS انجام می‌شود.
3. هسته محدودیت سرآیند، بدنه و زمان را اعمال می‌کند.
4. مسیر از snapshot حافظه پیدا می‌شود.
5. اگر backend یک JAR اجرایی باشد، درخواست به پورت همان JVM می‌رود.
6. اگر برنامه WAR باشد، درخواست با توکن به runtime حلقهٔ محلی می‌رود.
7. پاسخ به‌صورت جریانی برمی‌گردد و متریک محدود ثبت می‌شود.

## ۱۵. جریان یک عملیات مدیریت

1. کاربر در کنسول وارد می‌شود و توکن می‌گیرد.
2. کنسول فقط `/api/v1` را صدا می‌زند.
3. API نقش را سمت سرور بررسی می‌کند.
4. کارهای طولانی `202` و شناسهٔ عملیات برمی‌گردانند.
5. مدیر فرآیند را شروع یا متوقف می‌کند و فراداده را در SQLite می‌نویسد.
6. کنسول وضعیت را با polling یا SSE می‌بیند.

## ۱۶. آنچه این پروژه ادعا نمی‌کند

- اجرای بایت‌کد جاوا به‌صورت بومی داخل Rust
- حذف Tomcat توکار از JAR مربوط به Spring Boot
- سازگاری کامل Jakarta Servlet بدون TCK
- وجود Agent خروجی
- وجود مجوز منتشرشده برای خود پروژه
