---
cairn: spec
capability: shell
status: current
---

# Shell expansion

The `shell` module expands the shell syntax a configuration value may hold, and marks the fields the loader expands from the environment it reads.

### Requirement: Shell-expanded strings
`shell::expand` SHALL expand `$name`, `${name}` and `${name:-default}` through its lookup of the variables, then a leading `~`, alone or before a separator, to the home directory its other lookup answers, whatever the variables hold. A set variable SHALL be replaced by its value, an empty one included, an unset one by its default. A name is letters, digits and `_`; `$$` SHALL become one `$`; a `$` before anything else, or a `${` never closed, SHALL stay as it is. An unset variable without default SHALL leave the whole value as written rather than fail, and an unset home SHALL leave the tilde.

#### Scenario: A path under the home directory
- **GIVEN** a marked field holding `~/x`, the home directory being `/home/u`, `HOME` set or not
- **WHEN** the configuration is loaded
- **THEN** it holds `/home/u/x`

#### Scenario: An undefined variable
- **GIVEN** a marked field holding `$UNDEFINED/x`, the variable unset
- **WHEN** the configuration is loaded
- **THEN** it holds `$UNDEFINED/x`

### Requirement: The loader expands the marked fields from the environment it reads
A field read through `shell::expanded` or `shell::expanded_opt`, of any type built from a `String` (a `PathBuf` included), and loaded through `toml::load` SHALL be expanded from the values of the variables it names, each read through `EnvGet` once per load, and from the home directory of a leading `~`, read through `EnvHomeGet` once per load. No variable that no marked field names SHALL be read: a secret holding a `$` is never looked up. The same field read through any other deserializer, or buffered by serde before it is read (`flatten`, an untagged or an internally tagged enum), SHALL be read as written.

#### Scenario: A secret beside a marked path
- **GIVEN** an account holding `dir = "$DIR/mail"`, marked, and `password.raw = "pa$word"`
- **WHEN** the configuration is loaded
- **THEN** `DIR` is read through `EnvGet`, `word` is not, and the password stays `pa$word`
