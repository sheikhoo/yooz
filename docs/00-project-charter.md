# YOOZ Project Charter

## 1. Vision

YOOZ is a modern, lightweight Java Application Server designed around a
high-performance Rust Core and a Java execution environment. Its
long-term differentiator is the ability to deploy Java web applications,
including WAR artifacts, without requiring an externally installed
Tomcat or Jetty.

**Tagline:** Built for Speed.

## 2. Goals

-   Provide a fast HTTP ingress and reverse-proxy engine.
-   Launch, supervise, monitor, and configure Java application
    processes.
-   Provide a versioned Management API and a modern web Console.
-   Support embedded local management and standalone multi-server
    management.
-   Build a dedicated Jakarta Servlet container for WAR deployment as an
    advanced milestone.
-   Measure performance with reproducible benchmarks.
-   Support Linux and Windows, documenting capability differences.

## 3. Non-goals for the first MVP

-   Full Jakarta EE application server implementation.
-   EJB, CDI, JPA provider, JMS broker, or complete Jakarta EE platform.
-   Kubernetes operator or cluster scheduler.
-   HTTP/3.
-   Multi-tenancy.
-   Automatic code transformation of arbitrary applications.
-   Claiming Tomcat compatibility before evidence exists.

## 4. Product execution modes

### 4.1 Executable JAR

YOOZ starts an executable JAR as a child JVM process, checks its health,
routes traffic to it, and supervises its lifecycle. The application's
own embedded server remains part of that JVM.

### 4.2 WAR

The advanced target is a YOOZ-owned Servlet container implementing the
agreed Jakarta Servlet target. It must handle deployment lifecycle, web
application classloaders, servlet/filter lifecycle, sessions,
request/response semantics, listeners, error handling, multipart, and
async processing.

## 5. Success measures

-   A user can configure and launch multiple executable JAR
    applications.
-   YOOZ can route requests to healthy application instances.
-   Application crashes do not crash the Core.
-   Management endpoints are secured and loopback-only by default.
-   Console can monitor and manage the server through the API.
-   Benchmarks report p50/p95/p99 latency, throughput, errors, CPU, and
    separate Core/JVM memory.
-   WAR compatibility is measured against a declared test matrix, not
    marketing claims.

## 6. Quality attributes

  -----------------------------------------------------------------------
  Attribute                           Requirement
  ----------------------------------- -----------------------------------
  Performance                         Low overhead, measurable under
                                      repeatable load

  Reliability                         Graceful shutdown, bounded
                                      resources, process isolation

  Security                            Secure defaults, authentication,
                                      authorization, audit

  Compatibility                       Explicit Java and Servlet
                                      compatibility matrix

  Operability                         Logs, metrics, health checks,
                                      diagnostics

  Portability                         Linux and Windows support with
                                      documented differences

  Maintainability                     Modular workspace, ADRs, tests,
                                      clear contracts
  -----------------------------------------------------------------------

## 7. User personas

-   Java developer deploying Spring Boot services.
-   Platform engineer managing multiple applications.
-   Operations engineer monitoring health and logs.
-   Administrator managing access and server configuration.

## 8. Release strategy

-   `0.x`: development and experimental milestones.
-   `1.0`: production readiness only after security review, stability
    tests, documented support matrix, installer/package validation, and
    operational documentation.
