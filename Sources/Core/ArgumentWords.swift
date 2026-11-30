import Foundation

/// Command-line arguments typed as one line ("Other arguments" in the run form), split as a shell would: spaces
/// separate, single and double quotes keep spaces in, a backslash escapes the next character. Nothing is expanded
/// (no `$VAR`, no `*`): the words go straight to the process.
enum ArgumentWords {
    static func split(_ line: String) -> [String] {
        var words: [String] = []
        var word = ""
        var inWord = false
        var quote: Character?
        var escaped = false
        for character in line {
            if escaped {
                word.append(character)
                escaped = false
                inWord = true
            } else if character == "\\" && quote != "'" {
                escaped = true
            } else if let open = quote {
                if character == open { quote = nil } else { word.append(character) }
            } else if character == "'" || character == "\"" {
                quote = character
                inWord = true
            } else if character.isWhitespace {
                if inWord { words.append(word) }
                word = ""
                inWord = false
            } else {
                word.append(character)
                inWord = true
            }
        }
        if inWord || escaped { words.append(word) }
        return words
    }
}
