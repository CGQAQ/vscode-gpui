; Shell scripts
(comment) @comment
((string) @string (#set! "highlight.allow-overlap"))
[(raw_string) (ansi_c_string) (translated_string)] @string
((heredoc_body) @string (#set! "highlight.allow-overlap"))
(regex) @string.regex

; Commands
(command_name (word) @storage (#eq? @storage "alias"))
(command_name (word) @function.builtin (#any-of? @function.builtin
  "." ":" "bg" "bind" "break" "builtin" "caller" "cd" "command" "compgen" "complete" "compopt" "continue" "dirs"
  "disown" "echo" "enable" "eval" "exec" "exit" "false" "fc" "fg" "getopts" "hash" "help" "history" "jobs" "kill" "let"
  "logout" "mapfile" "popd" "printf" "pushd" "pwd" "read" "readarray" "return" "set" "shift" "shopt" "source" "suspend"
  "test" "times" "trap" "true" "type" "ulimit" "umask" "unalias" "wait"))
(command_name (_) @function)
(function_definition name: (word) @function)
(command argument: (word) @boolean (#match? @boolean "^-"))
(command argument: (concatenation . (word) @boolean (#match? @boolean "^-")))
(command argument: [(word) (number)] @string)
(command argument: (concatenation (word) @string))
(file_redirect destination: (word) @string)
(for_statement value: (word) @string)
(case_item value: (word) @string)
(array (word) @string)
(variable_assignment value: (word) @string)
(number) @number

; Names
(simple_expansion "$" @variable)
[(special_variable_name) (variable_name)] @variable
(expansion ["${" "}"] @variable)

; Words
["function"] @storage
["declare" "export" "local" "readonly" "typeset"] @storage.modifier
["case" "do" "done" "elif" "else" "esac" "fi" "for" "if" "in" "select" "then" "until" "while"] @keyword.control
["unset" "unsetenv"] @function.builtin
["&&" "||" "|" "|&" "&" ">" ">>" "<" "<<" "<<-" "<<<" ">&" "<&" "&>" "&>>" ">|"
 "=" "+=" "==" "!=" "=~" "<=" ">=" "!" "+" "-" "*" "/" "%" "**" "++" "--"] @operator
(test_operator) @operator
