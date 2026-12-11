// Paste fix for the embedded OpenCode web UI.
//
// The browser hands OpenCode the pasted image as a File whose `type` is
// whatever the pasteboard said. On macOS a copied screenshot or a "Copy" from
// Preview arrives as a TIFF with an empty type, so the composer labels it
// `application/octet-stream`. OpenCode only forwards `image/png`, `image/jpeg`,
// `image/webp` and `image/gif` to the model, so the attachment is dropped and
// the model receives just the file name — exactly the "I only see image.png"
// answer.
//
// This script sits in front of OpenCode's own paste handler:
//   * a supported image with the right type is left untouched;
//   * an image whose type is missing but whose bytes are PNG/JPEG/GIF/WebP is
//     relabelled;
//   * anything else the platform can decode (TIFF, BMP, HEIC…) is redrawn on a
//     canvas and re-encoded as PNG.
// The rewritten file is then delivered as a fresh paste event to the same
// element, so OpenCode's handler runs exactly as it would have.
//
// If nothing can be decoded, the original files are re-dispatched, so the
// behaviour is never worse than without this script.
(function () {
  var SUPPORTED = /^image\/(png|jpe?g|webp|gif)$/i

  function sniff(bytes) {
    if (bytes.length >= 4 && bytes[0] === 0x89 && bytes[1] === 0x50 && bytes[2] === 0x4e && bytes[3] === 0x47) {
      return 'image/png'
    }
    if (bytes.length >= 3 && bytes[0] === 0xff && bytes[1] === 0xd8 && bytes[2] === 0xff) {
      return 'image/jpeg'
    }
    if (bytes.length >= 3 && bytes[0] === 0x47 && bytes[1] === 0x49 && bytes[2] === 0x46) {
      return 'image/gif'
    }
    if (
      bytes.length >= 12 &&
      bytes[0] === 0x52 && bytes[1] === 0x49 && bytes[2] === 0x46 && bytes[3] === 0x46 &&
      bytes[8] === 0x57 && bytes[9] === 0x45 && bytes[10] === 0x42 && bytes[11] === 0x50
    ) {
      return 'image/webp'
    }
    return null
  }

  function decode(file) {
    return new Promise(function (resolve, reject) {
      var url = URL.createObjectURL(file)
      var image = new Image()
      image.onload = function () {
        resolve(image)
      }
      image.onerror = function () {
        URL.revokeObjectURL(url)
        reject(new Error('the platform cannot decode this image'))
      }
      image.src = url
    })
  }

  async function toPng(file) {
    var image = await decode(file)
    try {
      var canvas = document.createElement('canvas')
      canvas.width = image.naturalWidth || image.width
      canvas.height = image.naturalHeight || image.height
      if (!canvas.width || !canvas.height) throw new Error('empty image')
      var context = canvas.getContext('2d')
      if (!context) throw new Error('no 2d context')
      context.drawImage(image, 0, 0)
      var blob = await new Promise(function (resolve) {
        canvas.toBlob(resolve, 'image/png')
      })
      if (!blob) throw new Error('cannot encode PNG')
      return new File([blob], 'image.png', { type: 'image/png' })
    } finally {
      URL.revokeObjectURL(image.src)
    }
  }

  async function repair(file) {
    if (SUPPORTED.test(file.type)) return file
    var head = new Uint8Array(await file.slice(0, 12).arrayBuffer())
    var type = sniff(head)
    if (type) return new File([file], file.name || 'image', { type: type })
    try {
      return await toPng(file)
    } catch (error) {
      return null
    }
  }

  window.addEventListener(
    'paste',
    function (event) {
      if (event.__numtacPaste) return
      var data = event.clipboardData
      if (!data || !data.items || !data.items.length) return

      var files = []
      for (var index = 0; index < data.items.length; index += 1) {
        var item = data.items[index]
        if (item.kind !== 'file') continue
        var file = item.getAsFile()
        if (file) files.push(file)
      }
      if (!files.length) return
      if (files.every(function (file) { return SUPPORTED.test(file.type) })) return

      // Stop OpenCode's handler synchronously; the repaired event follows.
      event.stopImmediatePropagation()
      event.preventDefault()
      var target = event.target || document.activeElement

      Promise.all(files.map(repair)).then(function (repaired) {
        if (!target) return
        var next = new DataTransfer()
        for (var index = 0; index < repaired.length; index += 1) {
          next.items.add(repaired[index] || files[index])
        }
        var synthetic = new ClipboardEvent('paste', {
          clipboardData: next,
          bubbles: true,
          cancelable: true,
        })
        synthetic.__numtacPaste = true
        target.dispatchEvent(synthetic)
      })
    },
    true,
  )
})()
