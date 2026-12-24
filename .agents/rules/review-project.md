# Review — projektspezifisch: <Projekt>

Ergänzt `.agents/skills/code-review/SKILL.md`. Bei einem Widerspruch gilt die Rangfolge dort.

## Grundlagen

- Gemeinsame Designdokumente: <Pfad> (verbindlich, soweit die Tech Spec sie nennt)

## Build, Tests und deterministisches Gate

```sh
# Deterministisches Gate (Sprachen + Security: trivy, osv-scanner, cargo audit/deny, sdd)
dev-gate --pr

# Eigener Review-Build: nur Ordner unter $TMPDIR verwenden.
<configure>
<build>
<test>
sdd gate pre-merge
```

Statische Analyse & Security: `dev-gate --pr`, <weitere Werkzeuge und Aufrufe>

## Checkliste

**Architektur und Schichten**
- <Schichten, Targets/Crates, erlaubte Abhängigkeitsrichtung>

**Sicherheit (Invarianten & Grenzen)**
- <Vertrauensgrenzen, AuthZ-/Tenant-Policies, verpflichtende Wrapper/Sanitizer, die bei jeder Änderung gelten>
- <Explizit zulässige Ausnahmen inkl. Begründung, z. B. für `sec-patterns`-Warnungen>

**Daten und Threads**
- <Speichern, Nebenläufigkeit>

**Standards**
- <Sprachstandard, Compiler/Plattformen, Lizenzkopf, i18n, Abhängigkeitsregel>

## Bekannte, akzeptierte Befunde

- <Regel-ID: Grund, Verweis auf Issue>
