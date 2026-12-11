---
name: java
description: Build, test and write idiomatic Java or Kotlin with Maven or Gradle, using the project's wrapper.
---

# Java and Kotlin

## Detect

`pom.xml` is Maven; `build.gradle(.kts)` and `settings.gradle(.kts)` is
Gradle (Kotlin if `kotlin("jvm")` or `*.kt` files). Prefer the wrapper in
the repository, which pins the tool version, run by `sh` (`sh ./mvnw`,
`sh ./gradlew`): your sandbox runs no program from a folder it writes. The
JDK version is in `pom.xml` (`maven.compiler.release`), Gradle
`toolchain`, or `.java-version`/`.sdkmanrc`. Check `java -version`.
Multi-module: `<modules>` or `include(...)`.

## Commands

Maven:
```sh
sh ./mvnw -q verify                       # compile, test, package, checks
sh ./mvnw test -Dtest=ClassTest#method    # one test
sh ./mvnw -pl module -am test             # one module and what it needs
sh ./mvnw spotless:check checkstyle:check # if configured
```
Gradle:
```sh
sh ./gradlew build                        # compile, test, checks
sh ./gradlew test --tests 'pkg.ClassTest.method'
sh ./gradlew :module:test
sh ./gradlew spotlessCheck ktlintCheck detekt   # whichever the project has
```
Add `--offline` only if dependencies are cached; otherwise the network
resolves them. Plain `javac`/`kotlinc` only for single files.

JVM tools (Gradle, Maven, `java`) do not read `HTTPS_PROXY`: behind your
sandbox's proxy they fail with "Temporary failure in name resolution" for
repo.maven.apache.org. When `HTTPS_PROXY` is set, pass its host and port
as properties, for example in a shell:
```sh
u=${HTTPS_PROXY#*://}; u=${u#*@}; h=${u%:*}; p=${u##*:}; p=${p%/}
sh ./gradlew -Dhttps.proxyHost="$h" -Dhttps.proxyPort="$p" test
sh ./mvnw -Dhttps.proxyHost="$h" -Dhttps.proxyPort="$p" verify
```
(Gradle: put them in `GRADLE_OPTS` or `~/.gradle/gradle.properties` as
`systemProp.https.proxyHost`/`systemProp.https.proxyPort` so the daemon
gets them too.) Gradle may also be refused its `jspawnhelper`: that is a
sandbox refusal, handled as in your instructions.

## Idioms

- Java: immutable data (`record`, `final`), `Optional` for absent return
  values (not fields or parameters), try-with-resources, streams where
  they read clearly, `equals`/`hashCode` together, `List.of`.
- Specific exceptions, never swallowed; do not catch `Throwable`.
- Kotlin: `val` over `var`, null safety without `!!`, data classes,
  sealed classes with `when`, coroutines with structured scope.
- Tests: JUnit 5 (`@Test`, `@ParameterizedTest`), AssertJ or the existing
  assertion library, Mockito sparingly.
- Follow the existing formatter; do not reorganize imports by hand.

## Pitfalls

Mutable shared state and thread safety; `==` on strings; time zones in
`java.time`; checked exceptions; Spring or framework magic (annotations
change behavior: read config before assuming). Do not edit generated
sources or `target/`, `build/`. Dependency versions belong in the
BOM or version catalog.
