# ‘Reflower’: text un-hard-wrapping and re-flow tool

Reflower is a text re-flower that turns hard-wrapped texts with arbitrary line breaks into sentences and re-glues together hyphenated words, yielding neat paragraphs with one word per line. Ambiguous cases are marked separately, and the user is prompted to review each flagged doubtful decisions manually.
Insert your text into the left form and click the ‘Re-flow’ button – the result will appear on the right. The tool supports (as of now) English (British asnd US) and Russian dictionaries.
The programme runs locally on your machine; the data are never uploaded or transmitted online because the tool is written in WebAssembly and it is your browser and your CPU that are doing all the heavy-lifting.
Paste text in the left pane and the right pane updates as you type. British and American spelling evidence runs locally
The Rust library also returns test audit results in which the coordinates of each applied rule are marked by row and column number, as well as the rule label.



# Устранитель жёстких переносов «Устражёпер»

Перекомпоновщик «Устражёпер» превращает тексты, в которых разрывы строк не соответствуют предложениям, а слова разорваны дефисами при переносе, в аккуратные абзацы, где каждое слово начинается с новой строки. Неоднозначные случаи помечаются отдельно, и пользователю предлагается рассмотреть каждый из них отдельно. Вставьте текст в левое поле и нажмите на кнопку «Перекомпоновать» — результат появится справа. Программа поддерживает (пока) словари русского и английского языков (британский диалект и американский). Обработка происходит локально на вашем компьютере; данные никуда в сеть не утекают, так как обработчик написан на WebAssembly и работает локально в вашем браузере на вашем процессоре. Библиотека также возвращает результат аудита процесса, в котором места применения правил обработки помечены номерами строки и столбца, а также меткой правила.

# TODO

Анализатор длины предложений; показывать самое длинное и самое короткое предложение.

