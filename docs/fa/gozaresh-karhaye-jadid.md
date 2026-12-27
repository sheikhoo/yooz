# گزارش کارهای جدید YOOZ

تاریخ: ۲۰۲۶-۱۲-۲۴

این فایل کارهای تازه‌ای را ثبت می‌کند که بعد از فاز ۱۲ برای نزدیک‌تر شدن
به هدف عملیاتی محصول انجام شد. این کار فاز شماره‌دار جدیدی در
`docs/PHASES.md` نیست.

## هدف این مرحله

اپراتور باید بتواند بدون ویرایش دستی همه‌چیز:

- برنامه JAR یا WAR را در کنسول ثبت کند
- فایل `.war` را از Deployments بارگذاری کند
- وضعیت، لاگ، ممیزی و پیکربندی را از کنسول ببیند
- همان کارها را از CLI روی Management API انجام دهد

YOOZ هنوز جایگزین کامل Tomcat نیست و سازگاری Jakarta Servlet ادعا
نمی‌شود.

## آنچه اضافه شد

### کنسول

- فرم ثبت برنامه در صفحه Applications برای `EXECUTABLE_JAR` و `WAR`
- مسیر فایل باید از قبل روی خود سرور YOOZ وجود داشته باشد
- برای WAR فیلد Context path و برای JAR فیلد Backend address
- صفحه Deployments فایل `.jar` و `.war` را می‌پذیرد
- کارت‌های Overview شامل P95، نرخ خطا و اتصال‌های فعال شد
- صفحات جدید: Monitoring، Logs، Audit، Configuration
- صفحه جزئیات برنامه نوع، مسیر فایل و Context path را نشان می‌دهد
- Audit فقط برای `ADMINISTRATOR` و `SUPER_ADMIN` باز است

### API

- منبع Application فیلد `contextPath` را برمی‌گرداند
- مسیرهای موجود Monitoring، Logs، Audit و Configuration در کنسول استفاده
  شدند؛ قرارداد امنیتی API عوض نشد

### CLI

دستورهای جدید، وقتی `yooz run` در حال اجراست:

``` text
$env:YOOZ_PASSWORD = "..."
.\target\release\yooz.exe login --username admin
$env:YOOZ_TOKEN = "<token>"
.\target\release\yooz.exe apps list
.\target\release\yooz.exe apps start <id>
.\target\release\yooz.exe apps stop <id>
.\target\release\yooz.exe apps restart <id>
.\target\release\yooz.exe deploy --app <id> --file <path-to.war> --activate
```

پیش‌فرض آدرس مدیریت `http://127.0.0.1:9090` است. می‌توان
`YOOZ_MANAGEMENT_URL` را تنظیم کرد. فرمان‌های CLI فعلاً فقط `http://`
حلقهٔ محلی را پشتیبانی می‌کنند.

`apps start|stop|restart` و `deploy --activate` تا پایان عملیات مدیریت
منتظر می‌مانند. اگر برنامه هنوز در حال راه‌اندازی باشد، فعال‌سازی همزمان
رد می‌شود.

## روش استفاده برای WAR

۱. runtime و WAR را بسازید.
۲. YOOZ را اجرا کنید.
۳. در کنسول برنامه WAR را با مسیر فایل موجود ثبت کنید.
۴. در Deployments همان برنامه را انتخاب کنید و `.war` را بارگذاری و
   Activate کنید.
۵. برنامه را Start کنید.

نمونه مسیر fixture:

``` text
examples/war-fixtures/minimal-hello/target/minimal-hello.war
```

پاسخ مورد انتظار `/hello` برای این fixture: `hello-from-war`

## محدودیت‌هایی که هنوز باقی است

- سازگاری کامل Jakarta Servlet و اجرای TCK
- HTTP/2
- JSP، WebSocket، Compression
- متریک عمیق JVM مثل Heap، GC و Thread از JMX
- مدیریت کاربران از UI؛ ساخت کاربر همچنان با bootstrap یا
  `yooz user create` است
- cgroups و Job Objects
- Agent خروجی
- بنچمارک مقایسه‌ای با Tomcat
- مجوز پروژه؛ طبق تصمیم قبلی هنوز انتخاب نشده است
- JAR اجرایی Spring Boot همچنان Tomcat توکار خودش را نگه می‌دارد
- توقف runtime مربوط به WAR روی این میزبان حدود ۳۰ ثانیه طول کشید و به
  `shutdown_timeout_seconds` وابسته است
- ثبت برنامه از کنسول هنوز به مسیر فایل موجود روی سرور نیاز دارد؛ بارگذاری
  فایل مرورگر از صفحه Deployments انجام می‌شود
- توقف runtime مربوط به WAR روی این میزبان حدود ۳۰ ثانیه طول کشید و به
  `shutdown_timeout_seconds` وابسته است
- ثبت برنامه از کنسول هنوز به مسیر فایل موجود روی سرور نیاز دارد؛ بارگذاری
  فایل مرورگر از صفحه Deployments انجام می‌شود

## مستندات مرتبط

- `docs/war-compatibility-matrix.md`
- `docs/fa/rahnama-sakht-va-ejra.md`
- `docs/fa/rahnama-bakhshha.md`
- `yooz-console/README.md`
