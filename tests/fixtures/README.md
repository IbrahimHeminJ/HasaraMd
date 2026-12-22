# Fixture Project

![HasaraMd logo](logo.svg)

This fixture checks **relative images**, [relative links](docs/guide.md#install), [anchors](#api-table) and raw HTML.

<p align="center"><b>Centered raw HTML</b></p>

## API table

| Method | Path        | Auth |
|--------|-------------|:----:|
| GET    | `/files`    | no   |
| POST   | `/files/:id`| yes  |

## Nested quote with code

> Quote level one
>> Quote level two with `code`
>
> ```js
> console.log("inside a quote");
> ```

1. First
   ```sh
   echo "code in a list"
   ```
2. Second — with an em dash and émojis 🎉 ✓

Final paragraph with a hard  
line break.
